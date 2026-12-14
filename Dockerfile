FROM node:24-slim AS web
WORKDIR /app
RUN corepack enable
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml .npmrc tsconfig.json version.txt ./
COPY packages/ui ./packages/ui
COPY apps/web ./apps/web
RUN --mount=type=cache,id=pnpm-store,target=/pnpm/store \
    pnpm config set store-dir /pnpm/store && pnpm install --frozen-lockfile && pnpm --filter web build \
    && chmod -R a+rX,a-w /app/apps/web/dist

FROM rust:1-bookworm AS server
WORKDIR /app/apps/server
COPY version.txt /app/
COPY apps/server ./
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/apps/server/target \
    cargo build --release --locked && install -m 555 target/release/goaliath /goaliath \
    && mkdir -p -m 1777 /rootfs/data

FROM debian:bookworm-slim AS ort
# Microsoft's official ONNX Runtime, dlopened only when semantic search is enabled. It picks AVX/AVX2 kernels at
# runtime, so it also runs on CPUs without AVX. No model weights here: they download into /data/models at runtime.
ARG ORT_VERSION=1.32.0
ARG TARGETARCH
ADD https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-linux-x64-${ORT_VERSION}.tgz /tmp/amd64.tgz
ADD https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-linux-aarch64-${ORT_VERSION}.tgz /tmp/arm64.tgz
RUN tar -xzf /tmp/${TARGETARCH}.tgz -C /tmp && install -D -m 444 /tmp/onnxruntime-linux-*/lib/libonnxruntime.so.${ORT_VERSION} /ort/libonnxruntime.so

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=server /goaliath /app/goaliath
COPY --from=server /rootfs/ /
COPY --from=web /app/apps/web/dist /app/web
COPY --from=ort /ort/libonnxruntime.so /app/lib/libonnxruntime.so
# A world-writable sticky directory supports arbitrary UIDs in new named volumes; bind mounts need host permissions.
ENV GOALIATH_STATIC_DIR=/app/web GOALIATH_DB=/data/goaliath.db GOALIATH_ADDR=0.0.0.0:3000 \
    ORT_DYLIB_PATH=/app/lib/libonnxruntime.so
USER 65532:65532
EXPOSE 3000
VOLUME /data
# No shell or healthcheck utility is included; Compose can rely on restart.
CMD ["/app/goaliath"]
