# elohim-node cluster simulation

Use this fixture to inspect how two families could share data across a WAN while each keeps two nodes on its own LAN. **The checked-in Compose file cannot build the full stack from a fresh checkout.** You can check the topology before fixing either build.

## Inspect the fixture first

From the repository root, use Docker Compose v2 to list the services. This reads the configuration without building images, starting containers or creating volumes.

```bash
cd steward/node/simulation
docker compose config --services
```

Expect four family nodes and four storage services. If Compose reports a configuration error, resolve it before continuing. If the command is missing, check your Compose installation. The Bash helper `./simulate.sh` tries `docker compose` first and then `docker-compose`. Commands that need Compose exit with status 3 if neither is available.

The Johnson family uses `cluster-a-lan` (172.20.1.0/24). The Smith family uses `cluster-b-lan` (172.20.2.0/24). In each family, node 1 and its storage service also join `wan-bridge` (172.20.0.0/24). Node 2 and its storage service stay on the LAN.

| Service | LAN address | WAN address | Published host TCP ports |
| --- | --- | --- | --- |
| family-a-node-1 | 172.20.1.11 | 172.20.0.11 | 8081 HTTP, 9091 gRPC, 4011 P2P |
| storage-a-1 | 172.20.1.21 | 172.20.0.31 | 8091 HTTP, 9871 P2P |
| family-a-node-2 | 172.20.1.12 | — | — |
| storage-a-2 | 172.20.1.22 | — | — |
| family-b-node-1 | 172.20.2.11 | 172.20.0.21 | 8082 HTTP, 9092 gRPC, 4021 P2P |
| storage-b-1 | 172.20.2.21 | 172.20.0.41 | 8092 HTTP, 9872 P2P |
| family-b-node-2 | 172.20.2.12 | — | — |
| storage-b-2 | 172.20.2.22 | — | — |

These are port mappings. A service still has to listen on the container port. In particular, the node starts its HTTP dashboard on 8080 but the entry point starts no gRPC server on 9090.

## Before starting containers

Both builds in [docker-compose.yml](docker-compose.yml) need attention.

* The [node Dockerfile](../Dockerfile) copies the manifest and source from `steward/node`. Its [Cargo manifest](../Cargo.toml) also needs crates under the repository's `elohim/` and `crates/` directories. The build must include those dependencies and preserve their relative paths.
* The [storage Dockerfile](../../../elohim/elohim-storage/Dockerfile) expects the repository root as its build context. Compose gives it only `elohim/elohim-storage`, so even its copy of `elohim/elohim-storage/Cargo.toml` cannot resolve. Set the context and Dockerfile path together. The build also needs access to the conductor image named by `CONDUCTOR_SOURCE_IMAGE`.

Use an isolated Docker host with the listed ports, subnets and container names free. Compose publishes ports without a loopback restriction. Use test data only. Each node mounts its matching file from [configs/](configs/) read-only at `/etc/elohim/elohim-node.toml`. The node reads `ELOHIM_NODE_ID`, `ELOHIM_CLUSTER_NAME` and `ELOHIM_DATA_DIR` as overrides. `RUST_LOG` controls tracing. The node CLI does not read the sample `ELOHIM_CLUSTER_KEY` values in Compose. Do not rely on them for membership control.

## Start and check a repaired stack

The following commands assume both builds have been fixed. Stay in `steward/node/simulation`. Starting the project creates containers, networks and persistent volumes. Check the build result before starting it.

```bash
docker compose build
```

If either build fails, stop here and compare the first missing path with the build contexts above. After both succeed, start the services and check for exits or restarts.

```bash
docker compose up -d
docker compose ps -a
docker compose logs --tail 50
```

Use `docker compose logs -f family-a-node-1` to follow one node or `docker compose logs -f` for the whole project. Ctrl-C stops following the logs and leaves the containers running.

With curl on the host, check the two published dashboards. Each health response should say `OK` in plain text. The metrics endpoints return Prometheus text. Use `/api/metrics` for JSON.

```bash
curl -fsS http://localhost:8081/health
curl -fsS http://localhost:8082/health
curl -fsS http://localhost:8081/metrics
curl -fsS http://localhost:8082/metrics
```

Check storage separately. If a sidecar shows as unhealthy despite a successful HTTP response, inspect its health check. Compose calls `wget`, while the storage image installs and uses `curl` for its own check.

```bash
curl -fsS http://localhost:8091/health
curl -fsS http://localhost:8092/health
curl -fsS http://localhost:8091/p2p/status
curl -fsS http://localhost:8092/p2p/status
curl -fsS http://localhost:8091/sync/v1/elohim/docs
curl -fsS http://localhost:8092/sync/v1/elohim/docs
```

If a request fails, inspect the matching service logs. A dashboard can respond even when P2P startup failed. Check that sync is enabled before interpreting the document lists. A positive peer count or two equal totals cannot tell you whether a particular document arrived.

## What the scenarios can show

The [node dashboard](../src/dashboard/mod.rs) has no `/api/documents` route. To test document transfer you need a client that writes valid changes through the [storage sync API](../../../elohim/elohim-storage/src/http.rs). The following are test goals. The fixture supplies no document writer.

* **Within one family**, write a distinct change on A1 and read it back from A2 on the LAN. Measure how long it takes. Discovery alone tells you nothing about delivery time.
* **Between families**, share a test document with neighborhood reach from A and verify the same change on B. Compare the document's change history on both sides.
* **During a partition**, verify that the two families cannot exchange changes before editing the same document independently. After reconnecting, check that both sides converge and account for both edits. The helper's `partition` and `heal` commands act only on the two primary nodes, assume the network name `simulation_wan-bridge` and ignore Docker network errors. Both storage services remain on the WAN. This leaves a path for changes to cross.
* **When a node stops**, check whether its replica still serves the expected data. Restart the first node and verify it receives changes made while it was down.

To rehearse only the last scenario's outage, first confirm both A dashboards respond. The commands below interrupt A1 until you start it again. Port 8081 should become unreachable. A2 should still return `OK` from inside its container.

```bash
docker compose exec -T family-a-node-2 wget -qO- http://localhost:8080/health
docker compose stop family-a-node-1
curl -fsS http://localhost:8081/health
docker compose exec -T family-a-node-2 wget -qO- http://localhost:8080/health
```

Restart A1 even if a check failed. Once the dashboard is listening again, repeat the health check. A2 has no mapping for port 8081, so this exercise alone cannot demonstrate failover or data recovery.

```bash
docker compose start family-a-node-1
docker compose logs --tail 50 family-a-node-1
curl -fsS http://localhost:8081/health
```

`./simulate.sh test` starts the project, probes storage, attempts a partition and recovery, then normally takes the project down. It can report success with zero peers or unverified sync. An early shell error can leave services running. Check `docker compose ps -a` afterward.

## Optional delay

Only use the latency profile on a disposable host where you trust the image with control of Docker. It mounts the host Docker socket into `gaiaadm/pumba:latest`. The profile requests 50 ms of delay with 10 ms of jitter for 24 hours on the two primary node containers. It names neither storage container and does not specify a WAN interface. Measure LAN and WAN traffic independently before drawing conclusions.

```bash
docker compose --profile latency up -d
docker compose logs wan-latency
```

## Stop and keep the data

Include the profile to remove the delay service too. This removes project containers and networks while retaining the eight named volumes.

```bash
docker compose --profile latency down
```

**Deleting volumes erases the simulation data.** Add `-v` to the shutdown command only if you intend to discard it. The separate `--rmi all` option requests removal of service images. Check for other users of the project before adding `--remove-orphans`, which also removes project containers absent from this file. The helper's `./simulate.sh clean` combines volume deletion, local image removal and orphan removal.
