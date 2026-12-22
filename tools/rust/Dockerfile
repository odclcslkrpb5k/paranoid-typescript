# The tools' whole build and check environment: the workstation needs only Docker (TC-9).
# Rust 1.99.1, the oldest toolchain in use among the projects that install these tools.
FROM rust:1.99.1@sha256:931c2c0531a8b143e044f0f3914dfe802f15bb3d1955f0b657e9359327ac2ffc

RUN rustup component add clippy rustfmt

# ShellCheck for the scripts (SH-14): a static binary, by digest (v0.11.0).
COPY --from=koalaman/shellcheck@sha256:61862eba1fcf09a484ebcc6feea46f1782532571a34ed51fedf90dd25f925a8d \
     /bin/shellcheck /usr/local/bin/shellcheck

# The one dependency, fetched here so that the checks need no network. Every user may write to the
# cache, since cargo locks it.
ENV CARGO_HOME=/opt/cargo
COPY Cargo.toml Cargo.lock /tmp/fetch/
COPY panic-sites/Cargo.toml /tmp/fetch/panic-sites/
COPY prove-checks/Cargo.toml /tmp/fetch/prove-checks/
COPY rust-checks/Cargo.toml /tmp/fetch/rust-checks/
COPY support/Cargo.toml /tmp/fetch/support/
RUN cd /tmp/fetch \
 && for crate in panic-sites prove-checks rust-checks support; do mkdir $crate/src && touch $crate/src/lib.rs; done \
 && cargo fetch --locked \
 && rm -rf /tmp/fetch && chmod -R a+rwX /opt/cargo

# The container runs as the workstation's user, whose files these must be able to change.
ENV HOME=/tmp
WORKDIR /repo/tools/rust
CMD ["./check"]
