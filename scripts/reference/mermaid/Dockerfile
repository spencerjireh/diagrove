# The M1 oracle of the evals: upstream Mermaid (MIT) pinned at 13.0.0, run only to
# write corpus/judge/mermaid/expected. Diagrove never ships or runs it
# (docs/specs/06-mermaid.md, MM4). The base image is pinned by digest; the package and
# everything it depends on by version and integrity in package-lock.json, which
# `npm ci` enforces. Build context is this directory.
FROM node@sha256:c88745c2d38bc82ba20d2bdfdb18423b1d2b8968dbcfc6dbae140044ed14b31e
WORKDIR /oracle
COPY package.json package-lock.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY structure.mjs ./
USER node
ENTRYPOINT ["node", "structure.mjs", "/corpus"]
