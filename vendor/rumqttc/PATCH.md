# rumqttc 0.25.1

Source from the Apache-2.0 crates.io archive, SHA-256 `0feff8d882bff0b2fddaf99355a10336d43dd3ed44204f85ece28cf9626ab519`. The library source is unchanged. Only the library and its README are included. The normalized manifest omits development targets, disables publishing and moves rustls-webpki from 0.102.8 to the patched 0.103 line. The older dependency supplies a public error type and otherwise forces two webpki versions into the graph. Remove both patches when a compatible upstream release drops the older dependency.
