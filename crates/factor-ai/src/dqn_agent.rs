use ndarray::{Array1, Array2};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Buy,
    Sell,
    Hold,
}

impl Action {
    pub fn to_index(self) -> usize {
        match self {
            Action::Buy => 0,
            Action::Sell => 1,
            Action::Hold => 2,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Action::Buy,
            1 => Action::Sell,
            _ => Action::Hold,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketState {
    pub price: f64,
    pub volume: f64,
    pub volatility: f64,
    pub kalman_velocity: f64,
    pub trend_strength: f64,
    pub position: f64,
    pub cash: f64,
    pub portfolio_value: f64,
    pub time_in_position: u32,
    pub drawdown: f64,
}

impl MarketState {
    pub fn to_vec(&self) -> Vec<f64> {
        vec![
            self.price / 100.0,
            self.volume / 10000.0,
            self.volatility,
            self.kalman_velocity,
            self.trend_strength,
            self.position / 10.0,
            self.cash / 10000.0,
            self.portfolio_value / 10000.0,
            self.time_in_position as f64 / 100.0,
            self.drawdown,
        ]
    }

    pub fn state_dim() -> usize {
        10
    }
}

#[derive(Clone)]
pub struct Experience {
    pub state: Vec<f64>,
    pub action: usize,
    pub reward: f64,
    pub next_state: Vec<f64>,
    pub done: bool,
}

struct ReplayBuffer {
    buffer: VecDeque<Experience>,
    capacity: usize,
}

impl ReplayBuffer {
    fn new(capacity: usize) -> Self {
        Self {
            buffer: VecDeque::new(),
            capacity,
        }
    }

    fn push(&mut self, exp: Experience) {
        if self.buffer.len() >= self.capacity {
            self.buffer.pop_front();
        }
        self.buffer.push_back(exp);
    }

    fn sample(&self, batch_size: usize) -> Vec<Experience> {
        let mut rng = rand::thread_rng();
        (0..batch_size)
            .map(|_| {
                let idx = rng.gen_range(0..self.buffer.len());
                self.buffer[idx].clone()
            })
            .collect()
    }

    fn len(&self) -> usize {
        self.buffer.len()
    }
}

#[derive(Clone)]
struct DenseLayer {
    weights: Array2<f64>,
    biases: Array1<f64>,
}

impl DenseLayer {
    fn new(input_dim: usize, output_dim: usize) -> Self {
        let mut rng = rand::thread_rng();
        let scale = (2.0 / (input_dim + output_dim) as f64).sqrt();
        let weights =
            Array2::from_shape_fn((input_dim, output_dim), |_| rng.gen_range(-scale..scale));
        let biases = Array1::zeros(output_dim);
        Self { weights, biases }
    }

    fn forward(&self, input: &Array1<f64>) -> Array1<f64> {
        input.dot(&self.weights) + &self.biases
    }
}

#[derive(Clone)]
struct QNetwork {
    layer1: DenseLayer,
    layer2: DenseLayer,
    layer3: DenseLayer,
}

impl QNetwork {
    fn new(state_dim: usize, action_dim: usize) -> Self {
        Self {
            layer1: DenseLayer::new(state_dim, 128),
            layer2: DenseLayer::new(128, 128),
            layer3: DenseLayer::new(128, action_dim),
        }
    }

    fn forward(&self, state: &Array1<f64>) -> Array1<f64> {
        let h1 = self.layer1.forward(state).mapv(|x| x.max(0.0));
        let h2 = self.layer2.forward(&h1).mapv(|x| x.max(0.0));
        self.layer3.forward(&h2)
    }

    fn copy_from(&mut self, other: &QNetwork) {
        self.layer1.weights.assign(&other.layer1.weights);
        self.layer1.biases.assign(&other.layer1.biases);
        self.layer2.weights.assign(&other.layer2.weights);
        self.layer2.biases.assign(&other.layer2.biases);
        self.layer3.weights.assign(&other.layer3.weights);
        self.layer3.biases.assign(&other.layer3.biases);
    }

    fn train_step(
        &mut self,
        state: &Array1<f64>,
        action: usize,
        target_q: f64,
        learning_rate: f64,
    ) -> f64 {
        let z1 = self.layer1.forward(state);
        let h1 = z1.mapv(|x| x.max(0.0));
        let z2 = self.layer2.forward(&h1);
        let h2 = z2.mapv(|x| x.max(0.0));
        let q_values = self.layer3.forward(&h2);

        let error = q_values[action] - target_q;
        let loss = error * error;

        let mut dq = Array1::zeros(q_values.len());
        dq[action] = 2.0 * error;

        let dw3 = outer_product(&h2, &dq);
        let db3 = dq.clone();
        let dh2 = dq.dot(&self.layer3.weights.t());

        let dz2 = &dh2 * &z2.mapv(|x| if x > 0.0 { 1.0 } else { 0.0 });

        let dw2 = outer_product(&h1, &dz2);
        let db2 = dz2.clone();
        let dh1 = dz2.dot(&self.layer2.weights.t());

        let dz1 = &dh1 * &z1.mapv(|x| if x > 0.0 { 1.0 } else { 0.0 });

        let dw1 = outer_product(state, &dz1);
        let db1 = dz1;

        let clip = 1.0;
        self.layer3.weights =
            &self.layer3.weights - &(dw3.mapv(|g| g.clamp(-clip, clip)) * learning_rate);
        self.layer3.biases =
            &self.layer3.biases - &(db3.mapv(|g| g.clamp(-clip, clip)) * learning_rate);
        self.layer2.weights =
            &self.layer2.weights - &(dw2.mapv(|g| g.clamp(-clip, clip)) * learning_rate);
        self.layer2.biases =
            &self.layer2.biases - &(db2.mapv(|g| g.clamp(-clip, clip)) * learning_rate);
        self.layer1.weights =
            &self.layer1.weights - &(dw1.mapv(|g| g.clamp(-clip, clip)) * learning_rate);
        self.layer1.biases =
            &self.layer1.biases - &(db1.mapv(|g| g.clamp(-clip, clip)) * learning_rate);

        loss
    }
}

fn outer_product(a: &Array1<f64>, b: &Array1<f64>) -> Array2<f64> {
    let n = a.len();
    let m = b.len();
    Array2::from_shape_fn((n, m), |(i, j)| a[i] * b[j])
}

pub struct DQNAgent {
    q_network: QNetwork,
    target_network: QNetwork,
    replay_buffer: ReplayBuffer,
    epsilon: f64,
    gamma: f64,
    learning_rate: f64,
    action_dim: usize,
}

impl DQNAgent {
    pub fn new(state_dim: usize, action_dim: usize) -> Self {
        let q_network = QNetwork::new(state_dim, action_dim);
        let target_network = q_network.clone();

        Self {
            q_network,
            target_network,
            replay_buffer: ReplayBuffer::new(100_000),
            epsilon: 1.0,
            gamma: 0.99,
            learning_rate: 1e-4,
            action_dim,
        }
    }

    pub fn select_action(&self, state: &MarketState) -> Action {
        let mut rng = rand::thread_rng();

        if rng.gen_bool(self.epsilon) {
            Action::from_index(rng.gen_range(0..self.action_dim))
        } else {
            let state_vec = Array1::from_vec(state.to_vec());
            let q_values = self.q_network.forward(&state_vec);
            let best_idx = q_values
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap())
                .map(|(i, _)| i)
                .unwrap_or(2);
            Action::from_index(best_idx)
        }
    }

    pub fn store_experience(&mut self, exp: Experience) {
        self.replay_buffer.push(exp);
    }

    pub fn train(&mut self, batch_size: usize) -> f64 {
        if self.replay_buffer.len() < batch_size {
            return 0.0;
        }

        let batch = self.replay_buffer.sample(batch_size);
        let mut total_loss = 0.0;

        for exp in &batch {
            let state = Array1::from_vec(exp.state.clone());
            let next_state = Array1::from_vec(exp.next_state.clone());

            let next_q = self.target_network.forward(&next_state);
            let max_next_q = next_q.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let done_mask = if exp.done { 0.0 } else { 1.0 };
            let target_q = exp.reward + self.gamma * max_next_q * done_mask;

            let loss = self
                .q_network
                .train_step(&state, exp.action, target_q, self.learning_rate);
            total_loss += loss;
        }

        self.epsilon *= 0.9995;
        self.epsilon = self.epsilon.max(0.01);

        total_loss / batch_size as f64
    }

    pub fn update_target_network(&mut self) {
        self.target_network.copy_from(&self.q_network);
    }

    pub fn epsilon(&self) -> f64 {
        self.epsilon
    }

    pub fn get_q_values(&self, state: &MarketState) -> Vec<f64> {
        let state_vec = Array1::from_vec(state.to_vec());
        self.q_network.forward(&state_vec).to_vec()
    }
}

pub fn calculate_reward(prev_state: &MarketState, action: &Action, new_state: &MarketState) -> f64 {
    let pnl = new_state.portfolio_value - prev_state.portfolio_value;

    let trading_penalty = match action {
        Action::Buy | Action::Sell => -0.001,
        Action::Hold => 0.0,
    };

    let drawdown_penalty = -new_state.drawdown.abs() * 0.1;
    let profit_bonus = if pnl > 0.0 { pnl * 0.5 } else { 0.0 };

    pnl + trading_penalty + drawdown_penalty + profit_bonus
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_state(price: f64, position: f64) -> MarketState {
        MarketState {
            price,
            volume: 5000.0,
            volatility: 0.03,
            kalman_velocity: 0.01,
            trend_strength: 0.6,
            position,
            cash: 1000.0,
            portfolio_value: 1000.0 + position * price,
            time_in_position: 10,
            drawdown: -0.02,
        }
    }

    #[test]
    fn test_action_roundtrip() {
        assert_eq!(Action::from_index(Action::Buy.to_index()), Action::Buy);
        assert_eq!(Action::from_index(Action::Sell.to_index()), Action::Sell);
        assert_eq!(Action::from_index(Action::Hold.to_index()), Action::Hold);
    }

    #[test]
    fn test_dqn_select_action() {
        let agent = DQNAgent::new(MarketState::state_dim(), 3);
        let state = make_state(50.0, 0.0);
        let action = agent.select_action(&state);
        assert!(matches!(action, Action::Buy | Action::Sell | Action::Hold));
    }

    #[test]
    fn test_dqn_store_and_train() {
        let mut agent = DQNAgent::new(MarketState::state_dim(), 3);
        let s1 = make_state(50.0, 0.0);
        let s2 = make_state(51.0, 1.0);

        for _ in 0..64 {
            agent.store_experience(Experience {
                state: s1.to_vec(),
                action: 0,
                reward: 0.5,
                next_state: s2.to_vec(),
                done: false,
            });
        }

        let loss = agent.train(32);
        assert!(loss >= 0.0);
    }
}
