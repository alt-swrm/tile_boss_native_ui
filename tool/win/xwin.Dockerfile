# cargo-xwin with the current stable toolchain and clippy: Windows (MSVC)
# builds from Linux, x64 and ARM64 (the ../setup recipe).
FROM messense/cargo-xwin:latest
RUN rustup toolchain install stable --profile minimal --component clippy \
 && rustup default stable \
 && rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc \
 && ln -s "$(command -v llvm-mt)" /usr/local/bin/mt.exe
# lld-link looks for mt.exe to embed the application manifest (build.rs);
# llvm-mt is compatible.
