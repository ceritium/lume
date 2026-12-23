# Two images: the site, and the one where each program of a visitor runs. From the root:
#   docker build -f site/deploy/Dockerfile --target sandbox -t lume-sandbox .
FROM rust:1.98-slim-bookworm AS build
WORKDIR /lume
COPY Cargo.toml Cargo.lock ./
COPY runtime runtime
COPY client client
COPY cli cli
RUN cargo build --release --locked
COPY site site
RUN cd site && ../target/release/lume build

FROM debian:bookworm-slim AS sandbox
COPY --from=build /lume/target/release/lume /usr/local/bin/lume
COPY site/deploy/inside /usr/local/bin/inside
USER 65534:65534
WORKDIR /tmp
ENTRYPOINT ["/usr/local/bin/inside"]

FROM build AS site
