//! Synchronize a project-supplied Cargo.lock without replacing Cargo's resolved
//! lockfile every time the generated crate is built.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

pub(crate) fn sync_project_lock(project_root: &Path, build_dir: &Path) -> Result<(), String> {
    sync(project_root, build_dir).map_err(|err| {
        format!(
            "ошибка синхронизации Cargo.lock из {} в {}: {err}",
            project_root.display(),
            build_dir.display()
        )
    })
}

fn sync(project_root: &Path, build_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(build_dir)?;
    if fs::canonicalize(project_root)? == fs::canonicalize(build_dir)? {
        return Ok(());
    }

    // Serialize the marker and destination updates across concurrent CLI builds.
    // The guard file keeps its inode; the OS releases its lock even after a crash.
    let _guard = crate::build_dir::lock_build_guard(build_dir)?;

    let destination = build_dir.join("Cargo.lock");
    let temp = build_dir.join(".aoc-project-lock.new");
    let applied = build_dir.join(".aoc-project-lock.applied");
    let pending = build_dir.join(".aoc-project-lock.pending");
    let seed = read_optional(&project_root.join("Cargo.lock"))?;
    let previous = read_optional(&applied)?;
    let interrupted = pending.try_exists()?;

    if let Some(seed) = seed {
        if !interrupted && previous.as_ref() == Some(&seed) {
            match fs::symlink_metadata(&destination) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(io::Error::other(format!(
                        "{} является символической ссылкой",
                        destination.display()
                    )));
                }
                Ok(metadata) if metadata.is_file() => return Ok(()),
                Ok(_) => {
                    return Err(io::Error::other(format!(
                        "{} не является файлом",
                        destination.display()
                    )));
                }
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
        }
        // Keep the intended seed until the destination has been replaced. If a
        // write fails, the next run always reapplies the then-current project input.
        fs::write(&pending, &seed)?;
        fs::write(&temp, seed)?;
        fs::rename(temp, destination)?;
        fs::rename(pending, applied)?;
    } else if previous.is_some() || interrupted {
        // Retire only a resolution previously seeded by this synchronizer.
        fs::write(&pending, [])?;
        remove_if_present(&destination)?;
        remove_if_present(&temp)?;
        remove_if_present(&applied)?;
        fs::remove_file(pending)?;
    }
    Ok(())
}

fn read_optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Project(PathBuf);

    impl Project {
        fn new(case: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "aoclang_project_lock_{case}_{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn updates_each_crate_and_preserves_cargo_resolution_between_seed_changes() {
        let project = Project::new("update");
        let project_lock = project.0.join("Cargo.lock");
        let builds = ["server", "client"].map(|role| project.0.join(".aocbuild").join(role));

        for dir in &builds {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("Cargo.lock"), "old unmarked resolution").unwrap();
            sync_project_lock(&project.0, dir).unwrap();
            assert_eq!(
                fs::read(dir.join("Cargo.lock")).unwrap(),
                b"old unmarked resolution"
            );
        }

        for seed in ["first seed", "updated seed"] {
            fs::write(&project_lock, seed).unwrap();
            for dir in &builds {
                let dest = dir.join("Cargo.lock");
                sync_project_lock(&project.0, dir).unwrap();
                assert_eq!(fs::read(&dest).unwrap(), seed.as_bytes());
                let resolved = format!("resolved {} for {seed}", dir.display());
                fs::write(&dest, &resolved).unwrap();
                sync_project_lock(&project.0, dir).unwrap();
                assert_eq!(fs::read(&dest).unwrap(), resolved.as_bytes());
                assert_eq!(fs::read(&project_lock).unwrap(), seed.as_bytes());
            }
        }

        let dest = builds[0].join("Cargo.lock");
        fs::remove_file(&dest).unwrap();
        sync_project_lock(&project.0, &builds[0]).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"updated seed");

        fs::remove_file(&project_lock).unwrap();
        for dir in &builds {
            let dest = dir.join("Cargo.lock");
            sync_project_lock(&project.0, dir).unwrap();
            assert!(!dest.exists());
            fs::write(&dest, "fresh resolution").unwrap();
            sync_project_lock(&project.0, dir).unwrap();
            assert_eq!(fs::read(&dest).unwrap(), b"fresh resolution");
        }
    }

    #[test]
    fn interrupted_update_reapplies_the_current_seed_or_retires_it() {
        let project = Project::new("interrupted");
        let source = project.0.join("Cargo.lock");
        let build = project.0.join("build");
        let dest = build.join("Cargo.lock");
        fs::write(&source, "old seed").unwrap();
        sync_project_lock(&project.0, &build).unwrap();

        for seed_still_present in [true, false] {
            fs::remove_file(&dest).unwrap();
            fs::create_dir(&dest).unwrap();
            fs::write(&source, "new seed").unwrap();
            assert!(sync_project_lock(&project.0, &build).is_err());
            fs::remove_dir(&dest).unwrap();
            fs::write(&dest, "incomplete resolution").unwrap();

            if seed_still_present {
                fs::write(&source, "old seed").unwrap();
                sync_project_lock(&project.0, &build).unwrap();
                assert_eq!(fs::read(&dest).unwrap(), b"old seed");
            } else {
                fs::remove_file(&source).unwrap();
                sync_project_lock(&project.0, &build).unwrap();
                assert!(!dest.exists());
            }
        }
    }

    #[test]
    fn identical_build_and_project_directories_leave_the_source_alone() {
        let project = Project::new("same_dir");
        let source = project.0.join("Cargo.lock");
        fs::write(&source, "user lock").unwrap();
        sync_project_lock(&project.0, &project.0.join(".")).unwrap();
        assert_eq!(fs::read(source).unwrap(), b"user lock");
        assert_eq!(fs::read_dir(&project.0).unwrap().count(), 1);
    }
}
