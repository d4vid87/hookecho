FROM python:3.11-slim-bookworm

RUN apt-get update \
    && apt-get install --yes --no-install-recommends ffmpeg util-linux \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /srv/hookecho
COPY services/incidents/server.py services/incidents/incidents.py services/incidents/media.py services/incidents/*.js services/incidents/*.css services/incidents/*.svg services/incidents/
COPY site/src/data/nexrad-sites.json site/src/data/
COPY web/program.html web/program.js web/

ENV HOOKECHO_REPORTS_DIRECTORY=/state
ENV HOOKECHO_REPORTS_BIND=0.0.0.0
USER 1000:1000
ENTRYPOINT ["python", "-B", "services/incidents/server.py"]
