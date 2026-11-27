const LINES: usize = 8;
const ROOM_MS: [f32; LINES] = [29.7, 35.9, 41.1, 47.3, 53.9, 61.7, 71.3, 83.9];
const LEFT: [f32; LINES] = [1., -1., 1., 1., -1., 1., -1., -1.];
const RIGHT: [f32; LINES] = [-1., 1., 1., -1., 1., 1., -1., -1.];
const NORMALIZE: f32 = 0.353_553_38;

struct DelayLine {
    buffer: Vec<f32>,
    head: usize,
}

impl DelayLine {
    fn new(frames: usize) -> Self {
        Self {
            buffer: vec![0.; frames.max(2)],
            head: 0,
        }
    }

    fn reset(&mut self) {
        self.buffer.fill(0.);
        self.head = 0;
    }

    fn front(&self) -> f32 {
        self.buffer[self.head]
    }

    fn push(&mut self, sample: f32) {
        self.buffer[self.head] = sample;
        self.head = (self.head + 1) % self.buffer.len();
    }

    fn delayed(&self, frames: f32) -> f32 {
        let size = self.buffer.len();
        let whole = frames as usize;
        let a = (self.head + size - whole) % size;
        let b = (a + size - 1) % size;
        let fraction = frames - whole as f32;
        self.buffer[a] + (self.buffer[b] - self.buffer[a]) * fraction
    }

    fn diffuse(&mut self, sample: f32) -> f32 {
        let buffered = self.front();
        let result = buffered - 0.64 * sample;
        self.push(sample + 0.64 * result);
        result
    }
}

pub struct Space {
    room: [DelayLine; LINES],
    diffusion: [[DelayLine; 2]; 2],
    echo: [DelayLine; 2],
    echo_low: [f32; 2],
    damp: [f32; LINES],
    feedback: [f32; LINES],
    decay: f32,
    delay: f32,
    rate: f32,
    soften: f32,
    glide: f32,
    remaining: usize,
}

impl Space {
    pub fn new(rate: f32) -> Self {
        let frames = |ms: f32| (rate * ms * 0.001).round() as usize;
        Self {
            room: ROOM_MS.map(|ms| DelayLine::new(frames(ms))),
            diffusion: [[4.7, 12.7], [6.1, 9.1]]
                .map(|times| times.map(|ms| DelayLine::new(frames(ms)))),
            echo: std::array::from_fn(|_| DelayLine::new(frames(1110.) + 4)),
            echo_low: [0.; 2],
            damp: [0.; LINES],
            feedback: [0.; LINES],
            decay: 0.,
            delay: 0.,
            rate,
            soften: 1.0 - (-std::f32::consts::TAU * 5500. / rate).exp(),
            glide: (1. / (rate * 0.026)).min(1.),
            remaining: 0,
        }
    }

    pub fn reset(&mut self) {
        for line in self
            .room
            .iter_mut()
            .chain(self.diffusion.iter_mut().flatten())
            .chain(&mut self.echo)
        {
            line.reset();
        }
        self.damp = [0.; LINES];
        self.echo_low = [0.; 2];
        self.delay = 0.;
        self.remaining = 0;
    }

    pub fn decay(&mut self, milliseconds: f32) {
        if self.decay != milliseconds {
            self.decay = milliseconds;
            self.feedback = ROOM_MS.map(|delay| 0.001_f32.powf(delay / milliseconds));
        }
    }

    pub fn process(
        &mut self,
        [left, right]: [f32; 2],
        room: f32,
        echo: f32,
        milliseconds: f32,
    ) -> [f32; 2] {
        if self.remaining == 0 && room == 0. && echo == 0. {
            return [left, right];
        }
        if left.abs().max(right.abs()) > 1e-7 {
            self.remaining = ((self.decay * 0.001 + 10.0) * self.rate) as usize;
        } else if self.remaining > 0 {
            self.remaining -= 1;
        } else {
            return [left, right];
        }

        let delay = milliseconds * self.rate * 0.001;
        if self.delay == 0. {
            self.delay = delay;
        }
        self.delay += (delay - self.delay) * self.glide;
        for channel in 0..2 {
            let delayed = self.echo[channel].delayed(self.delay);
            self.echo_low[channel] += (delayed - self.echo_low[channel]) * self.soften;
        }
        let feedback = echo * 0.55;
        self.echo[0].push(left + self.echo_low[1] * feedback);
        self.echo[1].push(right * 0.61 + self.echo_low[0] * feedback);
        let direct = [
            left + echo * self.echo_low[0],
            right + echo * self.echo_low[1],
        ];
        let mut diffused = direct;
        for (sample, stages) in diffused.iter_mut().zip(&mut self.diffusion) {
            for stage in stages {
                *sample = stage.diffuse(*sample);
            }
        }

        // Eight damped lines coupled with an orthogonal Householder reflection.
        for (line, state) in self.room.iter().zip(&mut self.damp) {
            *state += (line.front() - *state) * self.soften;
        }
        let sum = self.damp.iter().sum::<f32>() * 0.25;
        let mut wet = [0.; 2];
        for index in 0..LINES {
            let reflected = sum - self.damp[index];
            let input = NORMALIZE * 0.44 * (diffused[0] * LEFT[index] + diffused[1] * RIGHT[index]);
            self.room[index].push(input + reflected * self.feedback[index]);
            wet[0] += LEFT[index] * self.damp[index];
            wet[1] += RIGHT[index] * self.damp[index];
        }
        std::array::from_fn(|channel| {
            direct[channel] * (1. - room * 0.63) + wet[channel] * room * NORMALIZE
        })
    }
}
