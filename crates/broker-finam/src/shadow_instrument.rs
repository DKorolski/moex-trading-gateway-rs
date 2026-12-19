//! Closed market-data identities from accepted broker receipts. No string
//! routing, order authority, automatic expiry rollover or network discovery.
use broker_core::{Exchange, InstrumentId, Market};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowInstrument {
    Imoexf,
    Usdrubf,
    Riz6,
    Rih7,
}
impl ShadowInstrument {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Imoexf => "IMOEXF",
            Self::Usdrubf => "USDRUBF",
            Self::Riz6 => "RIZ6",
            Self::Rih7 => "RIH7",
        }
    }
    pub fn venue_symbol(self) -> &'static str {
        match self {
            Self::Imoexf => "IMOEXF@RTSX",
            Self::Usdrubf => "USDRUBF@RTSX",
            Self::Riz6 => "RIZ6@RTSX",
            Self::Rih7 => "RIH7@RTSX",
        }
    }
    pub fn asset_id(self) -> &'static str {
        match self {
            Self::Imoexf => "4631091",
            Self::Usdrubf => "3447194",
            Self::Riz6 => "5436517",
            Self::Rih7 => "5626289",
        }
    }
    pub fn tick(self) -> Decimal {
        match self {
            Self::Imoexf => Decimal::new(5, 1),
            Self::Usdrubf => Decimal::new(1, 2),
            Self::Riz6 => Decimal::new(10, 0),
            Self::Rih7 => Decimal::new(10, 0),
        }
    }
    pub fn instrument(self) -> InstrumentId {
        InstrumentId {
            symbol: self.symbol().into(),
            venue_symbol: Some(self.venue_symbol().into()),
            exchange: Exchange::Moex,
            market: Market::Futures,
        }
    }
    pub fn from_venue(value: &str) -> Option<Self> {
        [Self::Imoexf, Self::Usdrubf, Self::Riz6, Self::Rih7]
            .into_iter()
            .find(|s| s.venue_symbol() == value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rih7_identity_is_exact_and_distinct_from_riz6() {
        let i = ShadowInstrument::Rih7;
        assert_eq!(serde_json::to_string(&i).unwrap(), r#""rih7""#);
        assert_eq!(i.instrument().symbol, "RIH7");
        assert_eq!(i.asset_id(), "5626289");
        assert_eq!(i.tick(), Decimal::new(10, 0));
        assert_eq!(i.tick().scale(), 0);
        assert_eq!(ShadowInstrument::from_venue("RIH7@RTSX"), Some(i));
        assert_eq!(
            ShadowInstrument::from_venue("RIZ6@RTSX"),
            Some(ShadowInstrument::Riz6)
        );
        for alias in ["RIH7", "RTS-3.27", "RIH7@MISX", "rih7@rtsx"] {
            assert_eq!(ShadowInstrument::from_venue(alias), None);
        }
    }
}
