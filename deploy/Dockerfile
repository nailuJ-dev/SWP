FROM rust:bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY services/api/ services/api/
COPY policies/ policies/
RUN cargo build --locked --release -p swp-api
FROM debian:bookworm-slim
RUN useradd -r -u 10001 swp
COPY --from=build /src/target/release/swp-api /usr/local/bin/swp-api
USER 10001
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/swp-api"]
