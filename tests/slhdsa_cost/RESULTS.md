# The cost of one SLH-DSA check in ZisK

Made by `fit.py` from `data/runs.csv`. Units are ZisK cost units; one gas is 2,669.6 units.

| Crate | Set | a | b | max compressions | residual | cost at max (units) | base (gas) |
|---|---|---|---|---|---|---|---|
| fips205 | 128s | 8410821.4 | 21713.50 | 7715 | 0.0225 % | 175930496 | 65902 |
| fips205 | 192s | 246237683.6 | 22084.72 | 10534 | 0.0090 % | 478878141 | 179382 |
| fips205 | 256s | 331095750.1 | 21858.84 | 15884 | 0.0018 % | 678301569 | 254084 |
| slh-dsa | 128s | 2477393.3 | 20699.00 | 3893 | 0.0039 % | 83058595 | 31113 |
| slh-dsa | 192s | 127885069.9 | 21967.98 | 5268 | 0.0014 % | 243612379 | 91255 |
| slh-dsa | 256s | 177649164.6 | 23543.19 | 7943 | 0.0009 % | 364652747 | 136595 |

| Crate | per word (gas) | G for 0x7715 |
|---|---|---|
| fips205 | 30 | 66000 |
| slh-dsa | 30 | 31200 |

| Set | slh-dsa / fips205 at the maximum |
|---|---|
| 128s | 0.4721 |
| 192s | 0.5087 |
| 256s | 0.5376 |

The 128s ratio decides the design's 30 percent test (D5).
