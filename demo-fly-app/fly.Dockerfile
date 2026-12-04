FROM debian:bookworm-slim

WORKDIR /usr/app

RUN apt-get update \
 && apt-get install -y --no-install-recommends age busybox ca-certificates curl openssh-client runit serf util-linux \
 && rm -rf /var/lib/apt/lists/*

RUN curl -fsSL https://github.com/n0-computer/sendme/releases/download/v0.37.1/sendme-v0.37.1-linux-x86_64.tar.gz -o /tmp/sendme.tar.gz \
 && echo '6250f28ccf082a2f77a5bb2244c821783c8746b6cff4539be32cbcc03ef7d0a0  /tmp/sendme.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/sendme.tar.gz -C /usr/local/bin ./sendme \
 && rm /tmp/sendme.tar.gz

COPY --chmod=0755 vaultemort.sh /usr/local/bin/vaultemort
COPY demo-fly-app/production-server-scripts ./production-server-scripts/
COPY demo-fly-app/public ./public/

CMD ["./production-server-scripts/app-entry.sh"]
