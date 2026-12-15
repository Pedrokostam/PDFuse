use std::{borrow::Cow, fmt::Write, time::Duration};

use indicatif::{
    ParallelProgressIterator, ProgressBar, ProgressBarIter, ProgressDrawTarget, ProgressIterator, ProgressState,
    ProgressStyle,
};

use crate::register_progressbar;
use rayon::prelude::*;

// pub fn close_busy_indicator(){
// }

fn write_fine_time(duration: Duration, w: &mut dyn Write) {
    let secs = duration.as_secs();
    let _ = if secs == 0 {
        write!(w, "{:.2}s", duration.as_secs_f64())
    } else if secs < 60 {
        write!(w, "{secs}s")
    } else {
        write!(w, "{}m{:02}s", secs / 60, secs % 60)
    };
}

fn with_fine_time_keys(style: ProgressStyle) -> ProgressStyle {
    style
        .with_key("fine_elapsed", |s: &ProgressState, w: &mut dyn Write| {
            write_fine_time(s.elapsed(), w)
        })
        .with_key("fine_duration", |s: &ProgressState, w: &mut dyn Write| {
            write_fine_time(s.duration(), w)
        })
}

pub fn get_registered_busy_indicator(msg: &str) -> ProgressBar {
    let b = ProgressBar::with_draw_target(None, ProgressDrawTarget::hidden()).with_style(
        with_fine_time_keys(
            ProgressStyle::default_spinner()
                .template("{spinner} {msg} | {fine_elapsed}")
                .unwrap(),
        )
        .tick_strings(&[
            "▁▃▅▇█▇▅▃",
            "▃▅▇█▇▅▃▁",
            "▅▇█▇▅▃▁▃",
            "▇█▇▅▃▁▃▅",
            "█▇▅▃▁▃▅▇",
            "▇▅▃▁▃▅▇█",
            "▅▃▁▃▅▇█▇",
            "▃▁▃▅▇█▇▅",
        ]),
    );
    // hidden until registered: set_message/tick on a stderr-targeted bar draws outside the MultiProgress
    let b = b.with_message(msg.to_owned());
    let b = register_progressbar(b);
    b.enable_steady_tick(Duration::from_millis(50));
    b
}

/// Stops the spinner and leaves its line on screen with the final elapsed time.
pub fn finish_busy_indicator(bar: &ProgressBar) {
    bar.set_style(with_fine_time_keys(
        ProgressStyle::default_spinner()
            .template("{msg} | {fine_elapsed}")
            .unwrap(),
    ));
    bar.finish();
}

pub fn get_registered_progress_iterator<T, I>(
    items: I,
    message: impl Into<Cow<'static, str>>,
) -> ProgressBarIter<I::IntoIter>
where
    I: IntoIterator<Item = T> + ExactSizeIterator,
    I::IntoIter: ExactSizeIterator,
{
    let actual_iterator = items.into_iter();
    let count = actual_iterator.len() as u64;
    let p = get_progress_indicator(count, message);
    actual_iterator.progress_with(register_progressbar(p))
}

pub fn get_registered_progress_iterator_parallel<I>(
    items: I,
    message: impl Into<Cow<'static, str>>,
) -> ProgressBarIter<<I as IntoParallelIterator>::Iter>
where
    I: IntoParallelIterator,
    I::Iter: IndexedParallelIterator,
    I::Item: Send,
{
    let actual_par_iterator = items.into_par_iter();
    let count = actual_par_iterator.len() as u64;
    let p = get_progress_indicator(count, message);
    actual_par_iterator.progress_with(register_progressbar(p))
}

fn get_progress_indicator(
    total_count: impl Into<u64>,
    message: impl Into<Cow<'static, str>>,
) -> ProgressBar {
    ProgressBar::new(total_count.into())
        .with_style(
            with_fine_time_keys(
                ProgressStyle::default_spinner()
                    .template(
                        "{msg} {wide_bar:.green/dim} {pos}/{len} {fine_elapsed}/{fine_duration}",
                    )
                    .unwrap(),
            )
            .progress_chars("█▒░"),
        )
        .with_message(message)
}

pub struct BusyIndicator(ProgressBar);

impl BusyIndicator {
    pub fn new() -> Self {
        let bar = ProgressBar::new_spinner().with_style(
            ProgressStyle::default_spinner()
                .template("{spinner} {msg}")
                .unwrap(),
        );
        bar.enable_steady_tick(Duration::from_millis(150));
        BusyIndicator(bar)
    }
    pub fn new_with_message(message: &str) -> Self {
        let s = Self::new();
        s.0.set_message(message.to_owned());
        s
    }
    pub fn update(&self, new_status: &str) {
        self.0.set_message(new_status.to_owned());
    }
}

impl Default for BusyIndicator {
    fn default() -> Self {
        Self::new()
    }
}
