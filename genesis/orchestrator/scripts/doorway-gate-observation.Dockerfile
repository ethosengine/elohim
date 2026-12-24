# The local doorway gate, run once for a gate-only Edge build. Nothing here is published: the only
# output is the gate's receipt. doorway-gate-observation.sh stages the context and says why the
# gate runs in this image and not in the Jenkins builder container.
FROM rust:1.100.0-bookworm@sha256:30a9c647e188457aac6e0bd3f9d73ae725dc3f36e57a2808ba3dde653c7c6db8 AS toolchain
# The image holds the pinned compiler without these two, and the recipe runs both.
RUN rustup component add rustfmt clippy

FROM toolchain AS observe
COPY tools /tools
# Beside the checkout, never in it: an untracked package tree could make the source dirty.
COPY node_modules /node_modules
COPY src /src
# The context carries the commit as objects only.
RUN git -C /src checkout -q -f HEAD
ARG BRANCH_NAME
ARG BUILD_NUMBER
# This step ends 0 whatever the gate says. The receipt is the only thing that crosses out.
RUN BRANCH_NAME="$BRANCH_NAME" BUILD_NUMBER="$BUILD_NUMBER" \
    bash /src/genesis/orchestrator/scripts/doorway-gate-observation.sh --in-image /src /out

FROM scratch
COPY --from=observe /out /
