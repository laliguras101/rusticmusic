//! A Source wrapper that copies decoded samples into a ring buffer.
//!
//! The audio callback pulls samples from the decoder. We forward each one
//! unchanged and try to push it into a lock-free SPSC ring. A full ring means
//! the UI is not keeping up, so samples are dropped: the visualizer may skip a
//! frame, but playback is never blocked.

use std::time::Duration;

use ringbuf::HeapProd;
use ringbuf::traits::Producer;
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};

pub struct TapSource<S> {
    inner: S,
    producer: HeapProd<f32>,
}

impl<S> TapSource<S> {
    pub fn new(inner: S, producer: HeapProd<f32>) -> Self {
        Self { inner, producer }
    }
}

impl<S: Source<Item = f32>> Iterator for TapSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let sample = self.inner.next()?;
        let _ = self.producer.push_slice(&[sample]);
        Some(sample)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S: Source<Item = f32>> Source for TapSource<S> {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    #[inline]
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use ringbuf::HeapRb;
    use ringbuf::traits::{Consumer, Split};
    use rodio::source::SineWave;

    use super::*;

    #[test]
    fn forwards_samples_and_taps_them() {
        let (producer, mut consumer) = HeapRb::<f32>::new(1024).split();
        let source = SineWave::new(440.0).take_duration(Duration::from_millis(10));
        let mut source = TapSource::new(source, producer);

        let forwarded: Vec<f32> = source.by_ref().take(100).collect();
        assert_eq!(forwarded.len(), 100);
        assert_eq!(forwarded[0], 0.0, "sine starts at zero");

        let mut tapped = vec![0.0; 100];
        let read = consumer.pop_slice(&mut tapped);
        assert_eq!(read, 100);
        assert_eq!(tapped, forwarded, "the tap sees exactly what is played");
    }
}
