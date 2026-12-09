#!/usr/bin/env bash
# Keep developer and CI checkout paths out of the shipped panic locations.
set -eu

orig_pwd=$(pwd)
canonical_dir() {
    local p="$1"
    if [[ -d "$p" ]]; then
        (cd "$p" && pwd -P)
    else
        printf '%s' "$p"
    fi
}

# Resolve CARGO_HOME before cd so relative CARGO_HOME stays accurate.
raw_home="${HOME:-}"
raw_cargo_home="${CARGO_HOME:-${raw_home:+$raw_home/.cargo}}"
if [[ -n "$raw_cargo_home" && "$raw_cargo_home" != /* ]]; then
    raw_cargo_home="$orig_pwd/$raw_cargo_home"
fi

cd "$(dirname "$0")"
repo_root_logical=$(cd .. && pwd -L)
repo_root=$(cd .. && pwd -P)
toolchain_logical=$(rustc --print sysroot)
toolchain=$(canonical_dir "$toolchain_logical")

if [[ -z ${CARGO_ENCODED_RUSTFLAGS+x} ]]; then
    read -r -a flags <<< "${RUSTFLAGS:-}"
    CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\037'; printf '%s' "${flags[*]:-}")
fi

add_remap() {
    local from="$1"
    local to="$2"
    [[ -n "$from" ]] || return 0
    CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+$CARGO_ENCODED_RUSTFLAGS$'\037'}--remap-path-prefix=$from=$to"
}

# Later --remap-path-prefix flags win in rustc: put general prefixes first and specific ones last.
if [[ -n "$raw_home" ]]; then
    home_phys=$(canonical_dir "$raw_home")
    add_remap "$raw_home" "/user"
    if [[ "$home_phys" != "$raw_home" ]]; then
        add_remap "$home_phys" "/user"
    fi
fi
if [[ -n "$raw_cargo_home" ]]; then
    cargo_phys=$(canonical_dir "$raw_cargo_home")
    add_remap "$raw_cargo_home" "/cargo"
    if [[ "$cargo_phys" != "$raw_cargo_home" ]]; then
        add_remap "$cargo_phys" "/cargo"
    fi
    add_remap "$raw_cargo_home/registry/src" "/cargo/registry/src"
    if [[ "$cargo_phys" != "$raw_cargo_home" ]]; then
        add_remap "$cargo_phys/registry/src" "/cargo/registry/src"
    fi
fi
add_remap "$toolchain_logical" "/rust"
if [[ "$toolchain" != "$toolchain_logical" ]]; then
    add_remap "$toolchain" "/rust"
fi
add_remap "$repo_root_logical" "/aoc-lang"
if [[ "$repo_root" != "$repo_root_logical" ]]; then
    add_remap "$repo_root" "/aoc-lang"
fi

export CARGO_ENCODED_RUSTFLAGS
exec "${1:-wasm-pack}" build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm
