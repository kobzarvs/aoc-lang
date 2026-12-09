use std::process::Command;

pub fn c_compiler() -> Option<&'static str> {
    let compiler = ["clang", "cc", "gcc"].into_iter().find(|&candidate| {
        Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if compiler.is_none() {
        eprintln!("Пропущена внешняя проверка C: не найден clang, cc или gcc");
    }
    compiler
}
