# The Ostia node as one image: reth v2.11.0 with the ML-DSA precompiles (0x12, 0x13) added from the block time that the genesis names. Build it from the node/
# folder with the two base images that PINS pins:
#   docker build --build-arg NODE_BUILD_IMAGE=... --build-arg NODE_RUNTIME_IMAGE=... node
# It builds from node/Cargo.lock (--locked) with the toolchain in node/rust-toolchain.toml, and replaces reth's own image: the binary is at the same path
# and takes the same command line, so network/reth/launch.sh starts it as it starts reth, with the same flags and the same refusals.
ARG NODE_BUILD_IMAGE
ARG NODE_RUNTIME_IMAGE

FROM ${NODE_BUILD_IMAGE} AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang libclang-dev m4 pkg-config cmake \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /node
COPY rust-toolchain.toml Cargo.toml Cargo.lock ./
COPY stub-mldsa ./stub-mldsa
# The dependencies first, from an empty crate, so that a change to src/ does not rebuild reth's crates.
RUN mkdir src && printf 'fn main() {}\n' > src/main.rs && : > src/lib.rs \
 && cargo build --release --locked --bin ostia-reth
COPY src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked --bin ostia-reth && cp target/release/ostia-reth /ostia-reth

# The tests of the node's own code, on the same build (docker build --target test).
FROM build AS test
RUN cargo test --release --locked

FROM ${NODE_RUNTIME_IMAGE} AS run
COPY --from=build /ostia-reth /usr/local/bin/reth
LABEL org.opencontainers.image.licenses="Apache-2.0"
EXPOSE 8545 8546 8551
ENTRYPOINT ["/usr/local/bin/reth"]
