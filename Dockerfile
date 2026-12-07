FROM node:24-slim AS web
WORKDIR /app
RUN corepack enable
COPY . .
RUN pnpm install --frozen-lockfile && pnpm --filter web build

FROM rust:1-bookworm AS server
WORKDIR /app
COPY apps/server ./apps/server
WORKDIR /app/apps/server
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
# The server manifest is not yet available; assume its binary is goaliath-server.
COPY --from=server /app/apps/server/target/release/goaliath-server /app/goaliath-server
COPY --from=web /app/apps/web/dist /app/web
ENV GOALIATH_STATIC_DIR=/app/web GOALIATH_DB=/data/goaliath.db GOALIATH_ADDR=0.0.0.0:3000
EXPOSE 3000
VOLUME /data
CMD ["/app/goaliath-server"]
