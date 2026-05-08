use crate::types::MarketMakerQuote;
use chrono::Utc;

/// Avellaneda-Stoikov market maker for prediction markets.
/// Works in logit space: logit(p) = ln(p / (1-p))
pub struct AvellanedaStoikovMM {
    pub gamma: f64, // risk aversion
    pub sigma: f64, // volatility of probability
    pub dt: f64,    // time step
    pub kappa: f64, // order arrival rate parameter
}

impl AvellanedaStoikovMM {
    pub fn new(gamma: f64, sigma: f64, dt: f64, kappa: f64) -> Self {
        Self {
            gamma,
            sigma,
            dt,
            kappa,
        }
    }

    /// Compute reservation price in probability space
    /// r = p - q * gamma * sigma^2 * (T - t)
    /// where q is inventory (positive = long)
    pub fn reservation_price(&self, mid_prob: f64, inventory: f64, time_remaining: f64) -> f64 {
        let adjustment = inventory * self.gamma * self.sigma.powi(2) * time_remaining;
        (mid_prob - adjustment).clamp(0.001, 0.999)
    }

    /// Compute optimal spread
    /// delta = gamma * sigma^2 * (T-t) + (2/gamma) * ln(1 + gamma/kappa)
    pub fn optimal_spread(&self, time_remaining: f64) -> f64 {
        let risk_term = self.gamma * self.sigma.powi(2) * time_remaining;
        let arrival_term = (2.0 / self.gamma) * (1.0 + self.gamma / self.kappa).ln();
        risk_term + arrival_term
    }

    /// Generate bid/ask quotes
    pub fn quote(&self, mid_prob: f64, inventory: f64, time_remaining: f64) -> MarketMakerQuote {
        let reservation = self.reservation_price(mid_prob, inventory, time_remaining);
        let spread = self.optimal_spread(time_remaining);
        let half_spread = spread / 2.0;

        let bid = (reservation - half_spread).clamp(0.001, 0.999);
        let ask = (reservation + half_spread).clamp(0.001, 0.999);

        MarketMakerQuote {
            bid,
            ask,
            spread: ask - bid,
            reservation_price: reservation,
            inventory,
            timestamp: Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_mm() -> AvellanedaStoikovMM {
        AvellanedaStoikovMM::new(0.1, 0.05, 1.0, 1.5)
    }

    #[test]
    fn test_quotes_valid() {
        let mm = make_mm();
        let quote = mm.quote(0.5, 0.0, 10.0);

        assert!(
            quote.bid < quote.ask,
            "Bid {} should be < ask {}",
            quote.bid,
            quote.ask
        );
        assert!(quote.bid > 0.0, "Bid should be > 0");
        assert!(quote.ask < 1.0, "Ask should be < 1");
        assert!(quote.spread > 0.0, "Spread should be positive");
    }

    #[test]
    fn test_quotes_bounded_in_probability_space() {
        let mm = AvellanedaStoikovMM::new(0.5, 0.3, 1.0, 0.5);
        // Extreme parameters
        let quote = mm.quote(0.99, 100.0, 50.0);
        assert!(quote.bid >= 0.001 && quote.bid <= 0.999);
        assert!(quote.ask >= 0.001 && quote.ask <= 0.999);

        let quote2 = mm.quote(0.01, -100.0, 50.0);
        assert!(quote2.bid >= 0.001 && quote2.bid <= 0.999);
        assert!(quote2.ask >= 0.001 && quote2.ask <= 0.999);
    }
}
