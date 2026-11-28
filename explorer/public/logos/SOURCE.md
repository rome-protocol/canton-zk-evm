# Token logos

Copied when they were added, never fetched at runtime, from the `assets/` folder of the public Rome registry (github.com/rome-protocol/registry). The files are the registry's bytes. `server/token-logos.test.ts` pins each file's sha256 and git blob id.

| File | Used for | Registry release | Git blob | sha256 |
|---|---|---|---|---|
| cc.png | Canton Coin | v0.48.1 | a8a926f0195d6c39e3e348513c479d80114b54d2 | d92b5ed0a18fb4b1935959dc95d7de320d417fe117686e89fbe3dde1c31375b8 |
| eth.png | Ether and its wrapped token | v0.48.1 | 8ab888431c9ac47d907ce93f23e303238b1ae88f | 2ac70e552f096927b8d5758abc58b810df6d86a243605f9f97c49c18cb472959 |
| sol.png | SOL and its wrapped token | v0.48.1 | 7e2a75efa2c11f4fc3922252a59cdaa8dc57910b | 943c48e760ec717f55363835067d501ff4bd6825a29732a18955e141ba536602 |
| ostia.png | Rome's own tokens (the Ostia tile: Rome's mark in Rome purple on a Canton-lime rounded square) | v0.48.2 | d79e021cfd68b0116a5808f99e16cff577910a8c | 60210e988bcaf5a20cf81f62bd3b07ba6342c357e62c509621836b4f170a9550 |

Which token wears which logo is the `EXPLORER_TOKEN_LOGOS` setting (see the explorer's README), by address, never by symbol.
