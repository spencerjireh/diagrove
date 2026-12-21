# Reference renderer: draw.io's own export server, with the font set fixed to the
# open fonts Diagrove bundles (assets/fonts). The proprietary core fonts and the
# distribution's older Liberation build are removed, so Helvetica, Arial, Times and
# Courier resolve to the bundled Liberation 2.1.5 families through fontconfig's
# standard metric aliases. Build context is the repository root.
FROM jgraph/export-server@sha256:f4cca61c9319df91a3e6e305cf55db401a5761f1205d2e3b18d0f91db3ab6084
USER root
RUN rm -rf /usr/share/fonts/truetype/msttcorefonts /usr/share/fonts/truetype/liberation
COPY assets/fonts/liberation/*.ttf /usr/share/fonts/truetype/liberation/
RUN fc-cache -f
USER pptruser
