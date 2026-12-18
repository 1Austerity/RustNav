//! Bloqueo de rastreadores y publicidad mediante una lista de dominios conocidos.

const DOMINIOS: &[&str] = &[
    "2mdn.net",
    "adform.net",
    "adnxs.com",
    "adroll.com",
    "adsafeprotected.com",
    "adservice.google.com",
    "adsrvr.org",
    "advertising.com",
    "amazon-adsystem.com",
    "amplitude.com",
    "appsflyer.com",
    "bluekai.com",
    "bounceexchange.com",
    "casalemedia.com",
    "chartbeat.com",
    "clarity.ms",
    "criteo.com",
    "criteo.net",
    "crwdcntrl.net",
    "demdex.net",
    "doubleclick.net",
    "exelator.com",
    "fullstory.com",
    "google-analytics.com",
    "googleadservices.com",
    "googlesyndication.com",
    "googletagmanager.com",
    "googletagservices.com",
    "hotjar.com",
    "id5-sync.com",
    "liadm.com",
    "mathtag.com",
    "media.net",
    "mixpanel.com",
    "moatads.com",
    "mouseflow.com",
    "newrelic.com",
    "nr-data.net",
    "openx.net",
    "outbrain.com",
    "pubmatic.com",
    "quantserve.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "segment.io",
    "serving-sys.com",
    "sharethrough.com",
    "smartadserver.com",
    "taboola.com",
    "teads.tv",
    "tiktokv.com",
    "analytics.tiktok.com",
    "connect.facebook.net",
    "bat.bing.com",
    "mc.yandex.ru",
];

pub fn esta_bloqueado(host: &str) -> bool {
    DOMINIOS.iter().any(|dominio| {
        host == *dominio
            || host
                .strip_suffix(dominio)
                .is_some_and(|resto| resto.ends_with('.'))
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn bloquea_dominios_y_subdominios() {
        assert!(esta_bloqueado("doubleclick.net"));
        assert!(esta_bloqueado("stats.g.doubleclick.net"));
        assert!(!esta_bloqueado("nodoubleclick.net"));
        assert!(!esta_bloqueado("example.com"));
    }
}
