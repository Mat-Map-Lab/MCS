COPYRIGHT is musl's own file, from https://git.musl-libc.org/cgit/musl/plain/COPYRIGHT?h=v1.2.5
(musl 1.2.5: the version Rust's x86_64-unknown-linux-musl target links statically, per
rust-lang/rust src/ci/docker/scripts/musl.sh). It ships in the web planner's container image
(docker/planner.Dockerfile) beside mcs-serve, the one program there, which is linked with musl.
