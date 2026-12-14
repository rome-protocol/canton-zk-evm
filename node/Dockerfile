# The Ostia node as one image: reth v2.11.0 with the ML-DSA precompiles (0x12, 0x13, 0x14), the SLH-DSA ones (0x15, 0x16, 0x17) and frame transactions (type 0x06) added from the block times that the genesis names. Build it from the repository
# root (the core crates guest/mldsa, guest/slhdsa and guest/frames are outside node/) with the two base images that PINS pins:
#   docker build -f node/Dockerfile --build-arg NODE_BUILD_IMAGE=... --build-arg NODE_RUNTIME_IMAGE=... .
# node/Dockerfile.dockerignore keeps the rest of the repository out of the context. It builds from node/Cargo.lock (--locked) with the toolchain in node/rust-toolchain.toml, and replaces reth's own image: the binary is at the same path
# and takes the same command line, so network/reth/launch.sh starts it as it starts reth, with the same flags and the same refusals.
ARG NODE_BUILD_IMAGE
ARG NODE_RUNTIME_IMAGE

FROM ${NODE_BUILD_IMAGE} AS build
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang libclang-dev m4 pkg-config cmake \
 && rm -rf /var/lib/apt/lists/*
# libcrux turns its SIMD code on from build.rs (a compiler cfg, not a Cargo feature) on x86_64 and aarch64 unless these are set: the node must run the one
# portable path the guest runs. Set before the first cargo build; the `features` stage below reads the build scripts' output.
ENV LIBCRUX_DISABLE_SIMD128=1 LIBCRUX_DISABLE_SIMD256=1
WORKDIR /node
COPY node/rust-toolchain.toml node/Cargo.toml node/Cargo.lock ./
# Cargo.toml names the core crates as ../guest/mldsa, ../guest/slhdsa and ../guest/frames (which needs ../guest/frames-proved): /guest/... from /node.
COPY guest/mldsa /guest/mldsa
COPY guest/slhdsa /guest/slhdsa
COPY guest/frames /guest/frames
COPY guest/frames-proved /guest/frames-proved
# The dependencies first, from an empty crate, so that a change to src/ does not rebuild reth's crates.
RUN mkdir src && printf 'fn main() {}\n' > src/main.rs && : > src/lib.rs \
 && cargo build --release --locked --bin ostia-reth
COPY node/src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked --bin ostia-reth && cp target/release/ostia-reth /ostia-reth

# The tests of the node's own code, on the same build (docker build --target test).
# The integration tests (node/tests/*.rs) are copied in as well as src: with src alone cargo runs the library's unit tests and nothing else, and the stage passes. The step fails
# unless every tests/<name>.rs ran, by the line cargo prints for its binary.
FROM build AS test
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
COPY node/tests ./tests
# The fixture reader and the fixtures that conformance.rs replays are outside node/ (the tests read ../tests/frames/conformance).
COPY tests/frames/conformance /tests/frames/conformance
# The corpus test reads the test account's creation codes and the two prices files of the differential run, and runs the driver's `config` command (python3 of the build image), which
# imports the producer's pre-check: the driver and builder/precheck.py are copied at the paths the driver finds them from (the repository root is / here).
COPY accounts/test/vectors/frame-account.json /accounts/test/vectors/frame-account.json
COPY accounts/test/vectors/direct-account.json /accounts/test/vectors/direct-account.json
COPY tests/frames/differential/prices.json tests/frames/differential/prices-release.json tests/frames/differential/diff.py /tests/frames/differential/
COPY builder/precheck.py /builder/precheck.py
# release_fields.rs runs the genesis fields tool (python3 of the build image) on the chain's genesis and reads the result with the node's reader.
COPY network/mldsa-fields.py network/genesis.json /network/
# node_types.rs checks the block fixture that the explorer's and the builder's tests read (the tests' paths put it at /explorer/... from /node).
COPY explorer/test/fixtures/frames/node-rpc-block.json /explorer/test/fixtures/frames/node-rpc-block.json
RUN cargo test --release --locked 2>&1 | tee /tmp/test.log \
 && for f in tests/*.rs; do grep -q "Running tests/$(basename "$f")" /tmp/test.log || { echo "the integration test $f did not run" >&2; exit 1; }; done

# Every case of the port's fixtures (tests/frames/eels), replayed in the node: the workflow unpacks them into tests/frames/conformance/full (tests/frames/conformance/full.sh), and the
# count is the number of cases that must replay (none skipped, none failed).
FROM build AS conformance-full
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
ARG FRAMES_EXPECT_COUNT
COPY node/tests ./tests
COPY tests/frames/conformance /tests/frames/conformance
RUN test -n "$FRAMES_EXPECT_COUNT" && FRAMES_FIXTURES=/tests/frames/conformance/full/blockchain_tests:/tests/frames/conformance/full/state_tests \
    cargo test --release --locked --test conformance the_fixtures_replay_in_the_node -- --nocapture 2>&1 | tail -n 120

# The one portable path of libcrux, on every build that holds the check: the build scripts of libcrux-ml-dsa, -sha3 and -intrinsics must have turned no SIMD cfg on
# (prover/check-libcrux-portable.sh reads their output; `cargo tree` cannot see a cfg from build.rs), and no feature of theirs may be simd128 or simd256.
FROM build AS features
COPY prover/check-libcrux-portable.sh /check-libcrux-portable.sh
RUN set -e; /check-libcrux-portable.sh /node/target; cd /node; for c in libcrux-ml-dsa libcrux-sha3 libcrux-intrinsics; do \
      cargo tree --locked --target all -e features -i "$c" > "/tmp/tree-$c.txt"; \
      grep -q "^$c v" "/tmp/tree-$c.txt"; \
      if grep -E 'simd(128|256)' "/tmp/tree-$c.txt"; then echo "a SIMD feature of $c is on" >&2; exit 1; fi; \
    done; cat /tmp/tree-libcrux-ml-dsa.txt

FROM ${NODE_RUNTIME_IMAGE} AS run
COPY --from=build /ostia-reth /usr/local/bin/reth
LABEL org.opencontainers.image.licenses="Apache-2.0"
EXPOSE 8545 8546 8551
ENTRYPOINT ["/usr/local/bin/reth"]
