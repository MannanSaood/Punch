FROM golang:1.27-alpine AS builder
WORKDIR /app
COPY go.mod go.sum ./
RUN go mod download
COPY . .
RUN CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o /punch-server ./cmd

# The server is one static file that needs nothing else, so the image holds
# nothing else: no shell, no packages to patch, and no root user.
FROM scratch
COPY --from=builder /punch-server /punch-server
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/punch-server"]
