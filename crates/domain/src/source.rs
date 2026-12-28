//! Every place a figure can come from, with the credit it is owed.

use schemars::JsonSchema;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceId {
    Coingecko,
    Binance,
    Deribit,
    Tftc,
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
    Blackrock,
    Bitwise,
    Fidelity,
    Bitbo,
    AlphaVantage,
    /// The stored label names a source this list does not know.
    Unlisted,
    /// Worked out here from other readings.
    BtcIntel,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SourceCredit {
    pub id: SourceId,
    pub name: &'static str,
    pub url: &'static str,
    /// Null until the source's terms have been read and recorded.
    pub license: Option<&'static str>,
}

impl SourceId {
    pub const ALL: [Self; 23] = [
        Self::Coingecko,
        Self::Binance,
        Self::Deribit,
        Self::Tftc,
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
        Self::Blackrock,
        Self::Bitwise,
        Self::Fidelity,
        Self::Bitbo,
        Self::AlphaVantage,
        Self::Unlisted,
        Self::BtcIntel,
    ];

    pub fn credit(self) -> SourceCredit {
        let (name, url, license) = match self {
            Self::Coingecko => ("CoinGecko", "https://www.coingecko.com", None),
            Self::Binance => (
                "Binance",
                "https://www.binance.com",
                Some("CC BY-NC-SA 4.0"),
            ),
            Self::Deribit => ("Deribit", "https://www.deribit.com", None),
            Self::Tftc => (
                "TFTC, with data provided by SoSoValue",
                "https://www.tftc.io/bitcoin-etf-flows/",
                None,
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
            Self::Blackrock => ("BlackRock", "https://www.blackrock.com", None),
            Self::Bitwise => ("Bitwise", "https://bitbetf.com", None),
            Self::Fidelity => ("Fidelity", "https://institutional.fidelity.com", None),
            Self::Bitbo => ("Bitbo", "https://bitbo.io/treasuries/us-etfs/", None),
            Self::AlphaVantage => ("Alpha Vantage", "https://www.alphavantage.co", None),
            Self::Unlisted => ("Unlisted source", "", None),
            Self::BtcIntel => (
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
        }
    }

    /// The collectors record who supplied each fund's holdings as free text.
    pub fn from_holdings_label(label: &str) -> Self {
        let known = [
            ("cryptoetf", Self::Cryptoetf),
            ("blackrock", Self::Blackrock),
            ("bitwise", Self::Bitwise),
            ("fidelity", Self::Fidelity),
            ("bitbo", Self::Bitbo),
            ("av_", Self::AlphaVantage),
        ];
        known
            .into_iter()
            .find(|(prefix, _)| label.starts_with(prefix))
            .map_or(Self::Unlisted, |(_, source)| source)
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
            // Neither is a source: one is this project, the other an old label.
            if matches!(source, SourceId::BtcIntel | SourceId::Unlisted) {
                continue;
            }
            let credit = source.credit();
            let link = format!("[{}]({})", credit.name, credit.url);
            assert!(readme.contains(&link), "{link}");
        }
    }

    #[test]
    fn labels_written_by_the_collectors_are_recognised() {
        let labels = [
            ("cryptoetf_estimated+carried", SourceId::Cryptoetf),
            ("blackrock_holdings_csv", SourceId::Blackrock),
            ("bitwise_fund_page", SourceId::Bitwise),
            ("fidelity_research_quote+carried", SourceId::Fidelity),
            ("bitbo_etf_tracker", SourceId::Bitbo),
            ("av_etf_profile", SourceId::AlphaVantage),
            ("someone_else", SourceId::Unlisted),
        ];
        for (label, source) in labels {
            assert_eq!(SourceId::from_holdings_label(label), source);
        }
    }
}
