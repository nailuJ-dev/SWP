# Build from repository root: docker build -f research/evolution-fabric/Dockerfile -t swp-evolution:dev2 .
FROM golang:1.23.2 AS build
WORKDIR /src
COPY research/evolution-fabric/go.mod research/evolution-fabric/*.go ./
RUN CGO_ENABLED=0 go build -trimpath -o /swp-evolution .
FROM scratch
COPY --from=build /swp-evolution /swp-evolution
USER 65532:65532
ENTRYPOINT ["/swp-evolution"]
