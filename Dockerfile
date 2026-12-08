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
    && mkdir -m 1777 /data

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=server /goaliath /app/goaliath
COPY --from=server /data /data
COPY --from=web /app/apps/web/dist /app/web
# A world-writable sticky directory supports arbitrary UIDs in new named volumes; bind mounts need host permissions.
ENV GOALIATH_STATIC_DIR=/app/web GOALIATH_DB=/data/goaliath.db GOALIATH_ADDR=0.0.0.0:3000
USER 65532:65532
EXPOSE 3000
VOLUME /data
# No shell or healthcheck utility is included; Compose can rely on restart.
CMD ["/app/goaliath"]
