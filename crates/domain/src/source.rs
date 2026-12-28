//! Every place a figure can come from, with the credit it is owed.

use schemars::JsonSchema;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceId {
    Coingecko,
    Binance,
    Cryptoetf,
    Coinmetrics,
    MempoolSpace,
    NewYorkFed,
    FederalReserve,
    Treasury,
    Bls,
    Ecb,
    NationalBankOfUkraine,
    Coinalyze,
    AlternativeMe,
    /// Finds the headlines. Each one is its outlet's.
    Gdelt,
    /// Worked out here from other readings.
    Derived,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SourceCredit {
    pub id: SourceId,
    pub name: &'static str,
    pub url: &'static str,
    /// Null when the source has terms of its own and no licence with a name.
    pub license: Option<&'static str>,
    pub license_url: Option<&'static str>,
    /// What the source asks to be shown with its figures, in its words.
    pub notice: Option<&'static str>,
}

const CC_BY_NC: &str = "https://creativecommons.org/licenses/by-nc/4.0/";
const CC_BY_NC_SA: &str = "https://creativecommons.org/licenses/by-nc-sa/4.0/";

impl SourceId {
    pub const ALL: [Self; 15] = [
        Self::Coingecko,
        Self::Binance,
        Self::Cryptoetf,
        Self::Coinmetrics,
        Self::MempoolSpace,
        Self::NewYorkFed,
        Self::FederalReserve,
        Self::Treasury,
        Self::Bls,
        Self::Ecb,
        Self::NationalBankOfUkraine,
        Self::Coinalyze,
        Self::AlternativeMe,
        Self::Gdelt,
        Self::Derived,
    ];

    pub fn credit(self) -> SourceCredit {
        let (name, url, license) = match self {
            Self::Coingecko => ("CoinGecko", "https://www.coingecko.com", None),
            Self::Binance => (
                "Binance",
                "https://www.binance.com",
                Some("CC BY-NC-SA 4.0"),
            ),
            Self::Cryptoetf => ("cryptoetf.today", "https://cryptoetf.today", None),
            Self::Coinmetrics => (
                "Coin Metrics Community",
                "https://coinmetrics.io/community-network-data/",
                Some("CC BY-NC 4.0"),
            ),
            Self::MempoolSpace => ("mempool.space", "https://mempool.space", None),
            Self::NewYorkFed => (
                "Federal Reserve Bank of New York",
                "https://www.newyorkfed.org/markets/reference-rates/effr",
                None,
            ),
            // The weights of the dollar index are theirs too.
            Self::FederalReserve => (
                "Federal Reserve Board",
                "https://www.federalreserve.gov/releases/",
                None,
            ),
            Self::Treasury => ("U.S. Treasury", "https://home.treasury.gov", None),
            Self::Bls => (
                "U.S. Bureau of Labor Statistics",
                "https://www.bls.gov/cpi/",
                Some("Public domain"),
            ),
            // The rates the dollar index is worked out from.
            Self::Ecb => (
                "European Central Bank",
                "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/",
                None,
            ),
            Self::NationalBankOfUkraine => {
                ("National Bank of Ukraine", "https://bank.gov.ua", None)
            }
            Self::Coinalyze => ("Coinalyze", "https://coinalyze.net", None),
            Self::AlternativeMe => (
                "alternative.me",
                "https://alternative.me/crypto/fear-and-greed-index/",
                None,
            ),
            Self::Gdelt => ("The GDELT Project", "https://www.gdeltproject.org", None),
            Self::Derived => (
                "bitcoin-data-api",
                "https://github.com/xabierlameiro/bitcoin-data-api",
                Some("MIT"),
            ),
        };
        SourceCredit {
            id: self,
            name,
            url,
            license,
            license_url: match self {
                Self::Binance => Some(CC_BY_NC_SA),
                Self::Coinmetrics => Some(CC_BY_NC),
                _ => None,
            },
            notice: self.notice(),
        }
    }

    fn notice(self) -> Option<&'static str> {
        match self {
            Self::Coingecko => Some("Powered by CoinGecko."),
            Self::NewYorkFed => Some(
                "The Effective Federal Funds Rate is subject to the Terms of Use posted at newyorkfed.org. The New York Fed is not responsible for its publication here, does not sanction or endorse any particular republication, and has no liability for your use.",
            ),
            Self::Bls => Some(
                "BLS.gov cannot vouch for the data or analyses derived from these data after the data have been retrieved from BLS.gov.",
            ),
            _ => None,
        }
    }

    /// As it is written in the document.
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|name| name.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_holds_every_source_once() {
        let unique: std::collections::HashSet<_> = SourceId::ALL.into_iter().collect();
        assert_eq!(unique.len(), SourceId::ALL.len());
    }

    #[test]
    fn the_readme_credits_every_source() {
        let readme = include_str!("../../../README.md");
        for source in SourceId::ALL {
            if source == SourceId::Derived {
                continue;
            }
            let credit = source.credit();
            let link = format!("[{}]({})", credit.name, credit.url);
            assert!(readme.contains(&link), "{link}");
        }
    }
}
