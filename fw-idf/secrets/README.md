# secrets/ — per-board identity, never committed

One directory per device id, as `scripts/site/make-certs.sh` writes them in
the main repository (`<out>/devices/<id>/`):

    secrets/stem-a/{ca.pem,cert.pem,key.pem}
    secrets/sensor-a/{ca.pem,cert.pem,key.pem}

The build reads `secrets/$TENDRIX_DEVICE/`, so building for a board whose
directory is missing fails at compile time rather than flashing a board that
cannot connect.
