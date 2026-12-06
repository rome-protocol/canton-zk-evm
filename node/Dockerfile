# The Ostia node as one image: reth v2.11.0 with the ML-DSA precompiles (0x12, 0x13) added from the block time that the genesis names. Build it from the repository
# root (the core crate guest/mldsa is outside node/) with the two base images that PINS pins:
#   docker build -f node/Dockerfile --build-arg NODE_BUILD_IMAGE=... --build-arg NODE_RUNTIME_IMAGE=... .
# node/Dockerfile.dockerignore keeps the rest of the repository out of the context. It builds from node/Cargo.lock (--locked) with the toolchain in node/rust-toolchain.toml, and replaces reth's own image: the binary is at the same path
# and takes the same command line, so network/reth/launch.sh starts it as it starts reth, with the same flags and the same refusals.
ARG NODE_BUILD_IMAGE
ARG NODE_RUNTIME_IMAGE

FROM ${NODE_BUILD_IMAGE} AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang libclang-dev m4 pkg-config cmake \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /node
COPY node/rust-toolchain.toml node/Cargo.toml node/Cargo.lock ./
# Cargo.toml names the core crate as ../guest/mldsa, which is /guest/mldsa from /node.
COPY guest/mldsa /guest/mldsa
# The dependencies first, from an empty crate, so that a change to src/ does not rebuild reth's crates.
RUN mkdir src && printf 'fn main() {}\n' > src/main.rs && : > src/lib.rs \
 && cargo build --release --locked --bin ostia-reth
COPY node/src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked --bin ostia-reth && cp target/release/ostia-reth /ostia-reth

# The tests of the node's own code, on the same build (docker build --target test).
FROM build AS test
RUN cargo test --release --locked

# The one portable path of libcrux, on every build that holds the check: no crate in the tree may turn on the SIMD code (Cargo unifies features across the
# dependency tree, so any one of them could). `cargo tree` must list libcrux-ml-dsa, and none of its features, nor its dependencies', may be simd128 or simd256.
FROM build AS features
RUN set -e; cd /node; for c in libcrux-ml-dsa libcrux-sha3 libcrux-intrinsics; do \
      cargo tree --locked --target all -e features -i "$c" > "/tmp/tree-$c.txt"; \
      grep -q "^$c v" "/tmp/tree-$c.txt"; \
      if grep -E 'simd(128|256)' "/tmp/tree-$c.txt"; then echo "a SIMD feature of $c is on" >&2; exit 1; fi; \
    done; cat /tmp/tree-libcrux-ml-dsa.txt

FROM ${NODE_RUNTIME_IMAGE} AS run
COPY --from=build /ostia-reth /usr/local/bin/reth
LABEL org.opencontainers.image.licenses="Apache-2.0"
EXPOSE 8545 8546 8551
ENTRYPOINT ["/usr/local/bin/reth"]
