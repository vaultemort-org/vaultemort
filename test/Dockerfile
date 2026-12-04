FROM debian:bookworm-slim

RUN apt-get update \
 && apt-get install -y --no-install-recommends age bash bats bats-assert bats-support ca-certificates coreutils curl iproute2 openssh-client serf shellcheck util-linux \
 && rm -rf /var/lib/apt/lists/*

RUN curl -fL https://github.com/n0-computer/sendme/releases/download/v0.37.1/sendme-v0.37.1-linux-x86_64.tar.gz -o /tmp/sendme.tar.gz \
 && echo '6250f28ccf082a2f77a5bb2244c821783c8746b6cff4539be32cbcc03ef7d0a0  /tmp/sendme.tar.gz' | sha256sum -c - \
 && tar -xzf /tmp/sendme.tar.gz -C /tmp ./sendme \
 && install -m 0755 /tmp/sendme /usr/local/bin/sendme \
 && rm -f /tmp/sendme /tmp/sendme.tar.gz

WORKDIR /vaultemort
COPY vaultemort.sh ./
COPY test/ ./test/

CMD ["bash", "test/check.sh"]
