FROM rust:1.100-bookworm
WORKDIR /vaultemort
ENV CARGO_PROFILE_DEV_DEBUG=0
RUN rustup component add clippy rustfmt
COPY Cargo.toml Cargo.lock ./
RUN cargo fetch --locked
COPY src ./src
COPY test/check.sh ./test/check.sh
RUN cargo test --locked --all-targets --no-run
CMD ["./test/check.sh"]
