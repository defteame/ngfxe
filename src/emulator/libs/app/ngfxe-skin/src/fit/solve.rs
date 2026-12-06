// SPDX-License-Identifier: MPL-2.0

//! Damped least squares (Levenberg–Marquardt) over a small dense system, its Jacobian by forward differences, each
//! column computed only where the parameter reaches.

/// A least-squares problem: its residuals at a parameter vector, and which residuals a parameter reaches.
pub trait Problem {
    /// The residuals at `x`, in a fixed order.
    fn residuals(&self, x: &[f64]) -> Vec<f64>;

    /// The residuals' Jacobian column for parameter `j` at `x`, whose residuals are `r0`: by default a forward
    /// difference over every residual.
    fn column(&self, x: &[f64], j: usize, r0: &[f64], h: f64) -> Vec<f64> {
        let mut y = x.to_vec();
        if let Some(v) = y.get_mut(j) {
            *v += h;
        }
        let r = self.residuals(&y);
        r.iter().zip(r0).map(|(a, b)| (a - b) / h).collect()
    }
}

/// Solves `a x = b` for a symmetric positive definite `a` (`n × n`, row-major) by Cholesky; `None` when it is not.
#[must_use]
pub(crate) fn cholesky_solve(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut l = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= l[i * n + k] * l[j * n + k];
            }
            if i == j {
                if s <= 0.0 || !s.is_finite() {
                    return None;
                }
                l[i * n + i] = s.sqrt();
            } else {
                l[i * n + j] = s / l[j * n + j];
            }
        }
    }
    let mut y = vec![0.0; n];
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i * n + k] * y[k];
        }
        y[i] = s / l[i * n + i];
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = y[i];
        for k in i + 1..n {
            s -= l[k * n + i] * x[k];
        }
        x[i] = s / l[i * n + i];
    }
    Some(x)
}

fn cost(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// Minimises the sum of the squared residuals from `x`, at most `iterations` accepted steps; the parameters found.
#[must_use]
pub fn minimise(p: &dyn Problem, x: &[f64], iterations: usize) -> Vec<f64> {
    let n = x.len();
    let mut x = x.to_vec();
    let mut r = p.residuals(&x);
    let mut c = cost(&r);
    let mut lambda = 1e-3;
    let mut accepted = 0;
    let mut tries = 0;
    while accepted < iterations && tries < iterations * 4 {
        tries += 1;
        let m = r.len();
        // the Jacobian, column by column
        let cols: Vec<Vec<f64>> = (0..n).map(|j| p.column(&x, j, &r, 1e-4)).collect();
        let mut jtj = vec![0.0; n * n];
        let mut jtr = vec![0.0; n];
        for i in 0..n {
            let ci = &cols[i];
            jtr[i] = (0..m).map(|k| ci[k] * r[k]).sum();
            for j in 0..=i {
                let cj = &cols[j];
                let v: f64 = (0..m).map(|k| ci[k] * cj[k]).sum();
                jtj[i * n + j] = v;
                jtj[j * n + i] = v;
            }
        }
        loop {
            let mut a = jtj.clone();
            for i in 0..n {
                a[i * n + i] += lambda * (jtj[i * n + i] + 1e-6);
            }
            let b: Vec<f64> = jtr.iter().map(|v| -v).collect();
            let Some(d) = cholesky_solve(&a, &b, n) else {
                lambda *= 10.0;
                if lambda > 1e8 {
                    return x;
                }
                continue;
            };
            let y: Vec<f64> = x.iter().zip(&d).map(|(a, b)| a + b).collect();
            let ry = p.residuals(&y);
            let cy = cost(&ry);
            if cy < c {
                let small = d.iter().all(|v| v.abs() < 1e-3);
                x = y;
                r = ry;
                c = cy;
                lambda = (lambda / 3.0).max(1e-7);
                accepted += 1;
                if small {
                    return x;
                }
                break;
            }
            lambda *= 4.0;
            if lambda > 1e8 {
                return x;
            }
        }
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Line;
    impl Problem for Line {
        // y = a x + b through three points
        fn residuals(&self, x: &[f64]) -> Vec<f64> {
            [(0.0, 1.0), (1.0, 3.0), (2.0, 5.0)]
                .iter()
                .map(|(t, y)| x[0] * t + x[1] - y)
                .collect()
        }
    }

    #[test]
    fn a_line_is_found() {
        let x = minimise(&Line, &[0.0, 0.0], 20);
        assert!((x[0] - 2.0).abs() < 1e-6 && (x[1] - 1.0).abs() < 1e-6, "{x:?}");
        let s = cholesky_solve(&[4.0, 2.0, 2.0, 3.0], &[2.0, 1.0], 2).expect("positive definite");
        assert!((s[0] - 0.5).abs() < 1e-12 && s[1].abs() < 1e-12);
    }
}
