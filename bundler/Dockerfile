# Rundler at the pinned release with the patches of bundler/patches, built from the folder fetch.sh made (the build context).
# Use build.sh, which fetches the source and passes the build arguments and the named build context "tests" (bundler/test).
ARG BUILD_IMAGE
ARG RUNTIME_IMAGE

FROM ${BUILD_IMAGE} AS build
ARG NODE_VERSION
ARG NODE_SHA256
ARG YARN_VERSION
ARG YARN_SHA256
ARG FORGE_VERSION
ARG FORGE_SHA256
SHELL ["/bin/bash", "-euo", "pipefail", "-c"]
ENV UA="Rome Protocol rome@romeprotocol.com"

RUN apt-get update && apt-get install -y --no-install-recommends libclang-dev pkg-config protobuf-compiler xz-utils curl ca-certificates && rm -rf /var/lib/apt/lists/*

# Node, Yarn and Forge, each checked against its pinned SHA-256 before use.
RUN curl -A "$UA" -sSfL -o /tmp/node.tar.xz "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-x64.tar.xz" \
 && echo "${NODE_SHA256}  /tmp/node.tar.xz" | sha256sum -c - \
 && tar -xJf /tmp/node.tar.xz -C /usr/local --strip-components=1 && rm /tmp/node.tar.xz
RUN curl -A "$UA" -sSfL -o /tmp/yarn.tgz "https://registry.npmjs.org/yarn/-/yarn-${YARN_VERSION}.tgz" \
 && echo "${YARN_SHA256}  /tmp/yarn.tgz" | sha256sum -c - \
 && npm install -g /tmp/yarn.tgz && rm /tmp/yarn.tgz
RUN curl -A "$UA" -sSfL -o /tmp/foundry.tar.gz "https://github.com/foundry-rs/foundry/releases/download/v${FORGE_VERSION}/foundry_v${FORGE_VERSION}_linux_amd64.tar.gz" \
 && echo "${FORGE_SHA256}  /tmp/foundry.tar.gz" | sha256sum -c - \
 && tar -xz -f /tmp/foundry.tar.gz -C /usr/local/bin forge && rm /tmp/foundry.tar.gz

WORKDIR /app
COPY . .
RUN cargo build --release --locked --bin rundler

# The tracer that was just compiled into the binary (crates/sim/src/simulation/v0_7/tracer.rs includes this very file) must pass the same test as test/run.sh runs.
COPY --from=tests tracer.test.mjs /tracer-test/tracer.test.mjs
RUN TRACER_JS=/app/crates/sim/tracer/dist/validationTracerV0_7.js node --test /tracer-test/tracer.test.mjs

FROM ${RUNTIME_IMAGE}
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/rundler /usr/local/bin/rundler
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/rundler"]
