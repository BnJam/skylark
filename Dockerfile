FROM rust:1-bookworm AS build

WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY lib ./lib
COPY skills ./skills

RUN cargo build --locked --release --package skylark

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install --no-install-recommends -y ca-certificates git ripgrep \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --shell /usr/sbin/nologin skylark

COPY --from=build /src/target/release/skylark /usr/local/bin/skylark

USER skylark
WORKDIR /workspace
RUN git config --global --add safe.directory /workspace

ENTRYPOINT ["/usr/local/bin/skylark"]
