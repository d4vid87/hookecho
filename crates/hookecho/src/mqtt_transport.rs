//! Shared by the desktop publisher and standalone strikes relay.
use rumqttc::{tokio_rustls::rustls, Transport};

pub fn plaintext_credentials_allowed(host: &str) -> bool {
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Keep local plaintext brokers usable without trusting DNS names for the exception.
pub fn configure(
    opts: &mut rumqttc::MqttOptions,
    tls: bool,
    credentials: Option<(&str, &str)>,
) -> Result<(), &'static str> {
    if tls {
        let mut roots = rustls::RootCertStore::empty();
        roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        if roots.is_empty() {
            return Err("no trusted platform certificates for MQTT");
        }
        let config = rustls::ClientConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_safe_default_protocol_versions()
        .map_err(|_| "could not configure MQTT TLS")?
        .with_root_certificates(roots)
        .with_no_client_auth();
        opts.set_transport(Transport::tls_with_config(config.into()));
    } else if credentials.is_some() && !plaintext_credentials_allowed(&opts.broker_address().0) {
        return Err("enable TLS for MQTT credentials or use a numeric loopback address");
    }
    if let Some((user, password)) = credentials {
        opts.set_credentials(user, password);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_credentials_require_tls() {
        for host in [
            "broker.lan",
            "192.168.1.20",
            "127.0.0.1.example",
            "localhost",
        ] {
            let mut opts = rumqttc::MqttOptions::new("test", host, 1883);
            assert!(configure(&mut opts, false, Some(("user", "password"))).is_err());
            assert!(opts.credentials().is_none());
            assert!(configure(&mut opts, false, None).is_ok());
        }
        for host in ["127.0.0.1", "::1"] {
            let mut opts = rumqttc::MqttOptions::new("test", host, 1883);
            assert!(configure(&mut opts, false, Some(("user", "password"))).is_ok());
        }
    }
}
