FROM rust:1.100.1

WORKDIR /app

RUN apt-get update && apt-get install -y \
    libdbus-1-dev \
    pkg-config \
    dbus \
    dnsmasq-base \
    ethtool \
    hostapd \
    iproute2 \
    iw \
    network-manager \
    wpasupplicant \
    && rm -rf /var/lib/apt/lists/*

CMD ["/bin/bash"]
