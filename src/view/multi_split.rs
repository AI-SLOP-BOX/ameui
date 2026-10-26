use std::{cell::RefCell, rc::Rc};

use super::{SplitPaneView, StackAxis, View};

/// Builds an N-pane layout by composing the existing constrained SplitPane
/// primitive. Ratios are relative pane weights; callbacks report the local
/// ratio of the divider being dragged, indexed from left-to-right or
/// top-to-bottom.
pub fn multi_split_pane(
    axis: StackAxis,
    panes: Vec<View>,
    weights: Vec<f32>,
    on_change: impl FnMut(usize, f32) + 'static,
) -> Result<View, MultiSplitPaneError> {
    if panes.len() < 3 {
        return Err(MultiSplitPaneError::TooFewPanes);
    }
    if weights.len() != panes.len() {
        return Err(MultiSplitPaneError::WeightCount {
            panes: panes.len(),
            weights: weights.len(),
        });
    }
    if weights
        .iter()
        .any(|weight| !weight.is_finite() || *weight <= 0.0)
    {
        return Err(MultiSplitPaneError::InvalidWeight);
    }

    let total: f64 = weights.iter().map(|weight| f64::from(*weight)).sum();
    if !total.is_finite() || total <= 0.0 {
        return Err(MultiSplitPaneError::InvalidWeight);
    }
    if weights
        .iter()
        .any(|weight| f64::from(*weight) / total < 0.05)
    {
        return Err(MultiSplitPaneError::PaneBelowMinimum);
    }

    let callback = Rc::new(RefCell::new(on_change));
    Ok(compose(axis, panes, weights, 0, callback))
}

fn compose<F>(
    axis: StackAxis,
    mut panes: Vec<View>,
    mut weights: Vec<f32>,
    divider_index: usize,
    callback: Rc<RefCell<F>>,
) -> View
where
    F: FnMut(usize, f32) + 'static,
{
    let first = panes.remove(0);
    let first_weight = f64::from(weights.remove(0));
    let remaining_weight: f64 = weights.iter().map(|weight| f64::from(*weight)).sum();
    let ratio = (first_weight / (first_weight + remaining_weight)) as f32;
    let second = if panes.len() == 1 {
        panes.pop().unwrap_or_else(|| View::VStack(Vec::new()))
    } else {
        compose(
            axis,
            panes,
            weights,
            divider_index + 1,
            Rc::clone(&callback),
        )
    };
    SplitPaneView::new(axis, ratio, first, second)
        .on_change(move |ratio| (callback.borrow_mut())(divider_index, ratio))
        .into()
}

/// Invalid input for [`multi_split_pane`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MultiSplitPaneError {
    TooFewPanes,
    WeightCount { panes: usize, weights: usize },
    InvalidWeight,
    PaneBelowMinimum,
}

impl std::fmt::Display for MultiSplitPaneError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooFewPanes => formatter.write_str("multi-split needs at least three panes"),
            Self::WeightCount { panes, weights } => write!(
                formatter,
                "multi-split has {panes} panes but {weights} weights"
            ),
            Self::InvalidWeight => formatter.write_str("pane weights must be finite and positive"),
            Self::PaneBelowMinimum => {
                formatter.write_str("each pane must occupy at least 5% of the total size")
            }
        }
    }
}

impl std::error::Error for MultiSplitPaneError {}
