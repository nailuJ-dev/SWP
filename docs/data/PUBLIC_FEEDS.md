# External sources and ingestion (v0.5.1)

**Open data is not the same as open-source software or unrestricted commercial API access.** Record license, dataset version, attribution, retention, quota, provider and terms before enabling each source. All sources disabled by default; no vendor-side ingestion. Sources below focus on environmental monitoring, industrial resilience and civil GIS. No automatic external queries from agents; no forwarding of customer coordinates or graphs to a provider. External data are untrusted observations, not ground truth or validated predictions.

| Source | Scope / format | Integration status | Terms and source |
|---|---|---|---|
| USGS Earthquake | Recent earthquakes, Point GeoJSON, event timestamp + depth/magnitude | Go adapter implemented; synthetic fixtures tested; live qualification pending | https://earthquake.usgs.gov/earthquakes/feed/v1.0/geojson.php ; USGS attribution and verify contributed material |
| NASA EONET v3 | Natural-event metadata JSON, dated points | Go adapter implemented; polygons explicitly counted and skipped; synthetic fixtures tested; live qualification pending | https://eonet.gsfc.nasa.gov/docs/v3 ; individual sources may have separate terms |
| External customer GIS / sensor gateway | Authenticated push, FeatureCollection Point, stable ID, observed_at | Rust API path implemented; real API E2E pending | Customer contractual permissions; no arbitrary URL fetch |
| Copernicus Data Space | Sentinel Earth observation, STAC catalog and COG/assets | Backlog: catalog adapter, licensed asset download, raster ingestion | https://documentation.dataspace.copernicus.eu/APIs/STAC.html |
| NOAA/NWS | US meteorological alerts, GeoJSON/CAP, polygons / null geometry | Backlog: event + polygon schema, contact User-Agent and quotas | https://www.weather.gov/documentation/services-web-api |
| Open-Meteo | Weather forecast/reanalysis, JSON time series | Backlog: forecast versus observed time semantics; paid API for commercial access or qualified self-hosting | https://open-meteo.com/en/pricing ; CC BY 4.0 data, separate API service terms |
| OpenAQ v3 | Air quality station measurements | Backlog: API key, per-provider licensing, time series | https://docs.openaq.org/about/about ; https://docs.openaq.org/resources/licenses |
| OpenStreetMap | Civil basemap features, PBF extracts | Backlog: offline extracts, separate ODbL attribution and licensing review; not public tile scraping | https://www.openstreetmap.org/copyright |
| Géorisques | French natural and technological risks | Backlog: source-specific pagination and license | https://www.georisques.gouv.fr/acceder-la-carte-interactive-aux-bases-de-donnees-et-lapi |
| Hub'Eau | French hydrology / environmental water data | Backlog: time series and station metadata; verify conditions per endpoint | https://hubeau.eaufrance.fr/ |
| IGN / Géoplateforme | French cartography, elevation, aerial imagery | Backlog: tiled/raster ingestion, terms per dataset | https://geoservices.ign.fr/ |
| NASA FIRMS | Fire detection environmental metadata | Backlog: key, CSV/GeoJSON, time semantics and license checks | https://firms.modaps.eosdis.nasa.gov/ |
| Copernicus Climate Data Store | Historical climate/reanalysis, NetCDF/GRIB | Backlog: asynchronous acquisition, raster/time series | https://cds.climate.copernicus.eu/ |
| data.gouv.fr | French public-data catalog, heterogeneous formats | Backlog: explicit source approval, licenses, metadata, no arbitrary link crawling | https://www.data.gouv.fr/ |

## Connector contract

`source_id` is registered once per cell with name/kind/classification. A push batch is JSON with `source_id`, `observed_at` (RFC3339 UTC), `data` (FeatureCollection). A batch has one observation time, up to 500 point features, <= 2 MiB request. The ingestor token is separate from the operator token. The source must be registered before any ingestion. Provider raw values are retained as attributes where mapped; timestamps are not replaced by fetch time. `known_at` is the server ingestion time. A repeated identical observation is idempotent on the supported latest-state path. An older valid-time update for an already-known entity is rejected, not silently rewritten. No deletion based on omission from a feed; a missing event is not evidence that it has ended.

For streaming adapters, customer-managed MQTT/AMQP/Kafka/OPC-UA gateways may normalize to this authenticated HTTP push contract; native subscription, offset management, backpressure and exactly-once semantics are not implemented. Generic HTTP clients can push GeoJSON; arbitrary user-supplied upstream URLs, WebSockets, native brokers, raw binary, polygons, COG/STAC downloads and API-key brokerage are not implemented. Native adapters need license review, fixture conformance, network isolation and integration tests before promotion.

## Worker

Go stdlib only. Pull from two fixed public endpoints, or read a file in air-gap mode. No redirect, no implicit proxy, no cookies, no credentials to public providers, bounded HTTP and overall timeouts, max 8 MiB raw, max 10,000 points, batch size 100. No background scheduling is built in; run as a customer-controlled job. Live endpoints receive only fixed public GETs, never private coordinates. `-api` is administrator configuration, never a request parameter or model tool. Use HTTPS for non-loopback API. Restrict process networking to the approved provider hosts and customer API using an independently enforced egress gateway/firewall. Fixed hostnames do not eliminate DNS/TLS/supply-chain risk. The operator must explicitly opt in to live pull. Raw payload SHA-256 is written to a local receipt log; immutable raw archive/cursors/retry journal are not yet implemented. Failure stops subsequent batches; successfully written earlier batches remain and retry is safe for identical latest observations. A failed provider refresh must be monitored externally. Do not equate retrieval success with data validity.

```sh
cd connectors/publicfeeds
go test -race ./...
go build -o swp-feeds .
# Local fixture, no public network:
./swp-feeds -feed usgs -file fixtures/usgs.json -api http://127.0.0.1:8080
# Explicit public pull, only after approval:
./swp-feeds -feed eonet -allow-public-pull -api http://127.0.0.1:8080
```

Inject `SWP_INGEST_TOKEN` using the customer's secret manager before running the worker. Never put it in a command-line argument, browser, source file or public-provider header.


## v0.6 archive and retry
Live USGS/EONET acquisition requires explicit `-allow-public-pull` and private `-archive-dir`. Archive scope is a digest of cell, target API and feed, with a second digest for raw response bytes. It stores `response.json`, capture metadata, exact normalized batch JSON and digest-bound ack files. A successful API response is needed before each ack. Same content can resume without sending already acknowledged batches, but an acknowledgement crash window can lead to re-delivery. Use archived response file for retry of a prior pull. No automatic feed cursors, subscription streams or upstream retention guarantees. Existing catalogue priorities and licensing conditions remain unchanged.
