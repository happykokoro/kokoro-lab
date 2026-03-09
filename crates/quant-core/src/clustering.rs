use nalgebra::DMatrix;
use rand::Rng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};

/// K-means clustering result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KMeansResult {
    pub centroids: Vec<Vec<f64>>,
    pub labels: Vec<usize>,
    pub inertia: f64,
    pub iterations: usize,
}

/// Run k-means clustering on multi-dimensional data.
pub fn kmeans(data: &[Vec<f64>], k: usize, max_iter: usize) -> KMeansResult {
    let n = data.len();
    if n == 0 || k == 0 {
        return KMeansResult {
            centroids: Vec::new(),
            labels: Vec::new(),
            inertia: 0.0,
            iterations: 0,
        };
    }

    let dim = data[0].len();
    let k = k.min(n);

    // Initialize centroids using k-means++ seeding
    let mut rng = rand::rngs::StdRng::seed_from_u64(42);
    let mut centroids: Vec<Vec<f64>> = Vec::with_capacity(k);

    // Pick first centroid uniformly at random
    let first = rng.gen_range(0..n);
    centroids.push(data[first].clone());

    // Pick remaining centroids proportional to squared distance
    for _ in 1..k {
        let mut dists: Vec<f64> = data
            .iter()
            .map(|point| {
                centroids
                    .iter()
                    .map(|c| squared_euclidean(point, c))
                    .fold(f64::INFINITY, f64::min)
            })
            .collect();

        let total: f64 = dists.iter().sum();
        if total < 1e-15 {
            // All points are identical — pick any remaining
            let idx = rng.gen_range(0..n);
            centroids.push(data[idx].clone());
            continue;
        }

        // Normalize to probabilities
        for d in dists.iter_mut() {
            *d /= total;
        }

        // Roulette wheel selection
        let r: f64 = rng.gen();
        let mut cumulative = 0.0;
        let mut chosen = 0;
        for (i, &d) in dists.iter().enumerate() {
            cumulative += d;
            if cumulative >= r {
                chosen = i;
                break;
            }
        }
        centroids.push(data[chosen].clone());
    }

    let mut labels = vec![0usize; n];
    let mut iterations = 0;

    for iter in 0..max_iter {
        iterations = iter + 1;

        // Assignment step: assign each point to nearest centroid
        let mut changed = false;
        for (i, point) in data.iter().enumerate() {
            let mut best_k = 0;
            let mut best_dist = f64::INFINITY;
            for (j, centroid) in centroids.iter().enumerate() {
                let dist = squared_euclidean(point, centroid);
                if dist < best_dist {
                    best_dist = dist;
                    best_k = j;
                }
            }
            if labels[i] != best_k {
                labels[i] = best_k;
                changed = true;
            }
        }

        if !changed {
            break;
        }

        // Update step: recompute centroids as mean of assigned points
        let mut new_centroids = vec![vec![0.0; dim]; k];
        let mut counts = vec![0usize; k];

        for (i, point) in data.iter().enumerate() {
            let cluster = labels[i];
            counts[cluster] += 1;
            for (j, &val) in point.iter().enumerate() {
                new_centroids[cluster][j] += val;
            }
        }

        for (j, centroid) in new_centroids.iter_mut().enumerate() {
            if counts[j] > 0 {
                for val in centroid.iter_mut() {
                    *val /= counts[j] as f64;
                }
            } else {
                // Empty cluster — reinitialize to a random point
                let idx = rng.gen_range(0..n);
                *centroid = data[idx].clone();
            }
        }

        centroids = new_centroids;
    }

    // Compute inertia (total within-cluster sum of squares)
    let inertia: f64 = data
        .iter()
        .zip(labels.iter())
        .map(|(point, &label)| squared_euclidean(point, &centroids[label]))
        .sum();

    KMeansResult {
        centroids,
        labels,
        inertia,
        iterations,
    }
}

/// Silhouette score to evaluate clustering quality (-1 to 1, higher is better).
pub fn silhouette_score(data: &[Vec<f64>], labels: &[usize]) -> f64 {
    let n = data.len();
    if n < 2 || labels.len() != n {
        return 0.0;
    }

    let k = *labels.iter().max().unwrap_or(&0) + 1;
    if k < 2 {
        return 0.0;
    }

    let mut scores = Vec::with_capacity(n);

    for i in 0..n {
        let own_cluster = labels[i];

        // a(i): average distance to points in same cluster
        let mut same_sum = 0.0;
        let mut same_count = 0;
        for j in 0..n {
            if j != i && labels[j] == own_cluster {
                same_sum += euclidean_distance(&data[i], &data[j]);
                same_count += 1;
            }
        }
        let a = if same_count > 0 {
            same_sum / same_count as f64
        } else {
            0.0
        };

        // b(i): minimum average distance to any other cluster
        let mut b = f64::INFINITY;
        for cluster in 0..k {
            if cluster == own_cluster {
                continue;
            }
            let mut other_sum = 0.0;
            let mut other_count = 0;
            for j in 0..n {
                if labels[j] == cluster {
                    other_sum += euclidean_distance(&data[i], &data[j]);
                    other_count += 1;
                }
            }
            if other_count > 0 {
                let avg = other_sum / other_count as f64;
                if avg < b {
                    b = avg;
                }
            }
        }

        if b == f64::INFINITY {
            b = 0.0;
        }

        let s = if a.max(b) > 1e-15 {
            (b - a) / a.max(b)
        } else {
            0.0
        };
        scores.push(s);
    }

    scores.iter().sum::<f64>() / scores.len() as f64
}

/// Mahalanobis distance (for anomaly detection relative to a cluster).
pub fn mahalanobis_distance(point: &[f64], mean: &[f64], cov_inv: &DMatrix<f64>) -> f64 {
    let n = point.len();
    if n != mean.len() || cov_inv.nrows() != n || cov_inv.ncols() != n {
        return 0.0;
    }

    let diff: Vec<f64> = point.iter().zip(mean.iter()).map(|(a, b)| a - b).collect();
    let diff_vec = nalgebra::DVector::from_vec(diff);
    let result = diff_vec.transpose() * cov_inv * &diff_vec;
    result[(0, 0)].max(0.0).sqrt()
}

fn squared_euclidean(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| (x - y).powi(2)).sum()
}

fn euclidean_distance(a: &[f64], b: &[f64]) -> f64 {
    squared_euclidean(a, b).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_clusters(seed: u64) -> Vec<Vec<f64>> {
        let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
        let mut data = Vec::new();

        // Cluster 0: centered at (0, 0)
        for _ in 0..50 {
            let x: f64 = rng.gen::<f64>() * 0.5 - 0.25;
            let y: f64 = rng.gen::<f64>() * 0.5 - 0.25;
            data.push(vec![x, y]);
        }
        // Cluster 1: centered at (5, 5)
        for _ in 0..50 {
            let x: f64 = 5.0 + rng.gen::<f64>() * 0.5 - 0.25;
            let y: f64 = 5.0 + rng.gen::<f64>() * 0.5 - 0.25;
            data.push(vec![x, y]);
        }
        // Cluster 2: centered at (10, 0)
        for _ in 0..50 {
            let x: f64 = 10.0 + rng.gen::<f64>() * 0.5 - 0.25;
            let y: f64 = rng.gen::<f64>() * 0.5 - 0.25;
            data.push(vec![x, y]);
        }

        data
    }

    #[test]
    fn test_kmeans_correct_k() {
        let data = make_clusters(42);
        let result = kmeans(&data, 3, 100);

        assert_eq!(result.centroids.len(), 3, "Should produce 3 centroids");
        assert_eq!(result.labels.len(), 150, "Should label all 150 points");
        assert!(result.inertia > 0.0, "Inertia should be positive");
        assert!(
            result.iterations <= 100,
            "Should converge within 100 iterations"
        );

        // Check that each cluster has some points
        let mut counts = vec![0; 3];
        for &l in &result.labels {
            counts[l] += 1;
        }
        for (i, &c) in counts.iter().enumerate() {
            assert!(c > 0, "Cluster {i} should have some points, got 0");
        }
    }

    #[test]
    fn test_kmeans_well_separated_clusters() {
        let data = make_clusters(42);
        let result = kmeans(&data, 3, 100);

        // Points 0-49 should be in the same cluster
        let cluster_a = result.labels[0];
        let same_cluster_count = result.labels[0..50]
            .iter()
            .filter(|&&l| l == cluster_a)
            .count();
        assert!(
            same_cluster_count >= 45,
            "First 50 points should mostly be in same cluster, got {same_cluster_count}/50"
        );
    }

    #[test]
    fn test_kmeans_k_equals_1() {
        let data = make_clusters(42);
        let result = kmeans(&data, 1, 100);

        assert_eq!(result.centroids.len(), 1);
        assert!(result.labels.iter().all(|&l| l == 0));
    }

    #[test]
    fn test_kmeans_empty_data() {
        let data: Vec<Vec<f64>> = Vec::new();
        let result = kmeans(&data, 3, 100);
        assert!(result.centroids.is_empty());
        assert!(result.labels.is_empty());
        assert!((result.inertia - 0.0).abs() < 1e-15);
    }

    #[test]
    fn test_kmeans_1d_data() {
        let data: Vec<Vec<f64>> = vec![
            vec![1.0],
            vec![1.1],
            vec![1.2],
            vec![10.0],
            vec![10.1],
            vec![10.2],
        ];
        let result = kmeans(&data, 2, 100);

        // First 3 should be in same cluster, last 3 in another
        assert_eq!(result.labels[0], result.labels[1]);
        assert_eq!(result.labels[1], result.labels[2]);
        assert_eq!(result.labels[3], result.labels[4]);
        assert_eq!(result.labels[4], result.labels[5]);
        assert_ne!(result.labels[0], result.labels[3]);
    }

    #[test]
    fn test_silhouette_well_separated() {
        let data = make_clusters(42);
        let result = kmeans(&data, 3, 100);
        let score = silhouette_score(&data, &result.labels);

        assert!(
            score > 0.5,
            "Well-separated clusters should have high silhouette score, got {score}"
        );
    }

    #[test]
    fn test_silhouette_range() {
        let data = make_clusters(42);
        let result = kmeans(&data, 3, 100);
        let score = silhouette_score(&data, &result.labels);

        assert!(
            score >= -1.0 && score <= 1.0,
            "Silhouette score {score} should be in [-1, 1]"
        );
    }

    #[test]
    fn test_silhouette_single_cluster() {
        let data = make_clusters(42);
        let labels = vec![0; data.len()];
        let score = silhouette_score(&data, &labels);
        assert!(
            score.abs() < 1e-10,
            "Single cluster silhouette should be 0, got {score}"
        );
    }

    #[test]
    fn test_mahalanobis_identity_covariance() {
        // With identity covariance, Mahalanobis = Euclidean distance
        let cov_inv = DMatrix::identity(2, 2);
        let point = vec![3.0, 4.0];
        let mean = vec![0.0, 0.0];

        let dist = mahalanobis_distance(&point, &mean, &cov_inv);
        let expected = 5.0; // sqrt(9 + 16)
        assert!(
            (dist - expected).abs() < 1e-10,
            "Mahalanobis with identity should equal Euclidean: {dist} vs {expected}"
        );
    }

    #[test]
    fn test_mahalanobis_scaled_covariance() {
        // Covariance diag(4, 1) -> inv = diag(0.25, 1)
        let cov_inv = DMatrix::from_row_slice(2, 2, &[0.25, 0.0, 0.0, 1.0]);
        let point = vec![2.0, 1.0];
        let mean = vec![0.0, 0.0];

        let dist = mahalanobis_distance(&point, &mean, &cov_inv);
        // sqrt(2^2 * 0.25 + 1^2 * 1) = sqrt(1 + 1) = sqrt(2)
        let expected = 2.0_f64.sqrt();
        assert!(
            (dist - expected).abs() < 1e-10,
            "Mahalanobis distance: {dist} vs expected {expected}"
        );
    }

    #[test]
    fn test_mahalanobis_at_mean() {
        let cov_inv = DMatrix::from_row_slice(3, 3, &[1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 3.0]);
        let point = vec![1.0, 2.0, 3.0];
        let mean = vec![1.0, 2.0, 3.0];

        let dist = mahalanobis_distance(&point, &mean, &cov_inv);
        assert!(
            dist.abs() < 1e-10,
            "Distance at mean should be 0, got {dist}"
        );
    }

    #[test]
    fn test_mahalanobis_dimension_mismatch() {
        let cov_inv = DMatrix::identity(2, 2);
        let point = vec![1.0, 2.0, 3.0]; // 3D point, 2D covariance
        let mean = vec![0.0, 0.0, 0.0];

        let dist = mahalanobis_distance(&point, &mean, &cov_inv);
        assert!(
            dist.abs() < 1e-10,
            "Dimension mismatch should return 0, got {dist}"
        );
    }
}
