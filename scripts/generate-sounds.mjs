/**
 * Writes the music and sounds of the built-in soundpacks to `static/sounds/packs`.
 *
 * Everything is synthesized here, from melodies that are original or in the public domain, so Kable can ship it freely.
 * Needs `ffmpeg` on the PATH. Run with `npm run generate:sounds`, or with pack names after it
 * (`npm run generate:sounds retro cozy`) to write only those. The results are committed.
 */
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const RATE = 32000;
const OUTPUT = join(dirname(fileURLToPath(import.meta.url)), "../static/sounds/packs");
const NOTES = { C: 0, D: 2, E: 4, F: 5, G: 7, A: 9, B: 11 };

let seed = 1;
const noise = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;

/** `F#4` to a MIDI number. */
function midi(name) {
  const [, letter, accidental, octave] = /^([A-G])([#b]?)(\d)$/.exec(name);
  return NOTES[letter] + (accidental === "#" ? 1 : accidental === "b" ? -1 : 0) + (Number(octave) + 1) * 12;
}

const frequency = (note) => 440 * 2 ** ((note - 69) / 12);

/** Instruments: amplitude at `t` seconds for a note of `length` seconds. */
const INSTRUMENTS = {
  musicBox: (t, f) =>
    (Math.sin(2 * Math.PI * f * t) * Math.exp(-3 * t) +
      0.35 * Math.sin(2 * Math.PI * f * 3 * t) * Math.exp(-7 * t) +
      0.14 * Math.sin(2 * Math.PI * f * 5.4 * t) * Math.exp(-14 * t)) *
    Math.min(1, t * 400),
  bell: (t, f) =>
    (Math.sin(2 * Math.PI * f * t) * Math.exp(-2 * t) +
      0.5 * Math.sin(2 * Math.PI * f * 2.76 * t) * Math.exp(-4 * t) +
      0.25 * Math.sin(2 * Math.PI * f * 5.4 * t) * Math.exp(-8 * t)) *
    Math.min(1, t * 400),
  pluck: (t, f) => {
    let sum = 0;
    for (let harmonic = 1; harmonic <= 6; harmonic++) sum += (Math.sin(2 * Math.PI * f * harmonic * t) / harmonic) * Math.exp(-(3 + harmonic * 2.5) * t);
    return sum * Math.min(1, t * 300);
  },
  flute: (t, f, length) =>
    (Math.sin(2 * Math.PI * f * t + 0.25 * Math.min(1, t * 2) * Math.sin(2 * Math.PI * 5 * t)) + 0.18 * Math.sin(4 * Math.PI * f * t)) *
    envelope(t, length, 0.05, 0.12) *
    0.7,
  pad: (t, f, length) =>
    (Math.sin(2 * Math.PI * f * 1.002 * t) + Math.sin(2 * Math.PI * f * 0.998 * t) + 0.3 * Math.sin(4 * Math.PI * f * t)) * envelope(t, length, 0.35, 0.5) * 0.4,
  square: (t, f, length) => (((f * t) % 1 < 0.25 ? 1 : -1) * 0.5 + 0.25) * envelope(t, length, 0.004, 0.03) * (0.45 + 0.55 * Math.exp(-5 * t)),
  triangle: (t, f, length) => (4 * Math.abs(((f * t) % 1) - 0.5) - 1) * envelope(t, length, 0.004, 0.03),
  marimba: (t, f) => (Math.sin(2 * Math.PI * f * t) * Math.exp(-7 * t) + 0.3 * Math.sin(2 * Math.PI * f * 3.93 * t) * Math.exp(-28 * t)) * Math.min(1, t * 500),
  felt: (t, f) => {
    let sum = 0;
    for (let harmonic = 1; harmonic <= 5; harmonic++) sum += (Math.sin(2 * Math.PI * f * harmonic * t) / harmonic ** 2) * Math.exp(-(1.4 + harmonic * 1.1) * t);
    return sum * Math.min(1, t * 90);
  },
  glass: (t, f) =>
    (Math.sin(2 * Math.PI * f * t) * Math.exp(-1.3 * t) +
      0.22 * Math.sin(2 * Math.PI * f * 2.01 * t) * Math.exp(-2.2 * t) +
      0.1 * Math.sin(2 * Math.PI * f * 4.1 * t) * Math.exp(-6 * t)) *
    Math.min(1, t * 60),
  /** A warm synthesizer: two slightly different tones without the sharp highs. */
  synth: (t, f, length) => {
    let sum = 0;
    for (let harmonic = 1; harmonic <= 5; harmonic++) {
      const wave = Math.sin(2 * Math.PI * f * 1.003 * harmonic * t) + Math.sin(2 * Math.PI * f * 0.997 * harmonic * t);
      sum += (wave / harmonic) * Math.exp(-0.45 * (harmonic - 1) - 0.8 * harmonic * t);
    }
    return sum * envelope(t, length, 0.02, 0.25) * 0.5;
  },
  /** Slightly off-key on purpose, by another amount for every note. */
  kazoo: (t, f, length) => {
    const pitch = f * (1 + 0.014 * Math.sin(f * 7)) * (1 - 0.06 * Math.exp(-25 * t));
    const phase = 2 * Math.PI * pitch * t + 0.5 * Math.sin(2 * Math.PI * 6 * t);
    let sum = 0;
    for (let harmonic = 1; harmonic <= 9; harmonic++) sum += Math.sin(phase * harmonic) * (harmonic % 2 ? 0.34 : 0.2) * Math.exp(-0.14 * harmonic);
    return Math.tanh(sum * 2.2) * envelope(t, length, 0.025, 0.05) * 0.4;
  },
  bass: (t, f, length) => (Math.sin(2 * Math.PI * f * t) + 0.25 * Math.sin(4 * Math.PI * f * t)) * envelope(t, length, 0.01, 0.1) * Math.exp(-0.9 * t),
};

/** How long each instrument rings on after its note. */
const RING = {
  musicBox: 1.6,
  bell: 2.4,
  pluck: 0.9,
  flute: 0.12,
  pad: 0.5,
  square: 0.04,
  triangle: 0.04,
  marimba: 0.7,
  felt: 1.8,
  glass: 2.8,
  synth: 0.25,
  kazoo: 0.05,
  bass: 0.1,
};

function envelope(t, length, attack, release) {
  return Math.min(1, t / attack) * Math.min(1, Math.max(0, (length + release - t) / release));
}

class Track {
  constructor(seconds) {
    this.left = new Float32Array(Math.ceil(seconds * RATE));
    this.right = new Float32Array(this.left.length);
  }

  add(start, seconds, pan, sample) {
    const from = Math.round(start * RATE);
    const count = Math.round(seconds * RATE);

    for (let index = 0; index < count; index++) {
      const value = sample(index / RATE);
      // The end wraps around to the start, so that a track has no gap when it repeats.
      const at = (from + index) % this.left.length;
      this.left[at] += value * Math.min(1, 1 - pan);
      this.right[at] += value * Math.min(1, 1 + pan);
    }
  }

  note(instrument, note, start, length, volume, pan = 0) {
    const pitch = frequency(note);
    this.add(start, length + RING[instrument], pan, (t) => INSTRUMENTS[instrument](t, pitch, length) * volume);
  }

  /** A short burst of filtered noise: sleigh bells, a shaker, an explosion. */
  hit(start, seconds, volume, decay, { low = false, pan = 0 } = {}) {
    let previous = 0;
    this.add(start, seconds, pan, (t) => {
      const white = noise();
      const smooth = low ? previous + (white - previous) * 0.06 : white - previous;
      previous = low ? smooth : white;
      return smooth * volume * Math.exp(-decay * t) * Math.min(1, t * 500);
    });
  }

  reverb(amount) {
    for (const [channel, offset] of [
      [this.left, 0],
      [this.right, 23],
    ]) {
      const wet = new Float32Array(channel.length);

      for (const [delay, feedback] of [
        [1116, 0.8],
        [1188, 0.79],
        [1277, 0.78],
        [1356, 0.77],
      ]) {
        const line = new Float32Array(delay + offset);
        let position = 0;
        let damped = 0;
        // The first round only fills the echo, so that the end of the track is heard in its start.
        for (const isSecondRound of [false, true]) {
          for (let index = 0; index < channel.length; index++) {
            const echo = line[position];
            damped = echo * 0.7 + damped * 0.3;
            line[position] = channel[index] + damped * feedback;
            position = (position + 1) % line.length;
            if (isSecondRound) wet[index] += echo;
          }
        }
      }

      for (let index = 0; index < channel.length; index++) channel[index] += wet[index] * amount * 0.25;
    }
  }

  save(file, peak) {
    let highest = 0;
    for (let index = 0; index < this.left.length; index++) highest = Math.max(highest, Math.abs(this.left[index]), Math.abs(this.right[index]));

    const data = Buffer.alloc(44 + this.left.length * 4);
    data.write("RIFF", 0);
    data.writeUInt32LE(data.length - 8, 4);
    data.write("WAVEfmt ", 8);
    data.writeUInt32LE(16, 16);
    data.writeUInt16LE(1, 20);
    data.writeUInt16LE(2, 22);
    data.writeUInt32LE(RATE, 24);
    data.writeUInt32LE(RATE * 4, 28);
    data.writeUInt16LE(4, 32);
    data.writeUInt16LE(16, 34);
    data.write("data", 36);
    data.writeUInt32LE(data.length - 44, 40);

    for (let index = 0; index < this.left.length; index++) {
      data.writeInt16LE(Math.round((this.left[index] / highest) * peak * 32767), 44 + index * 4);
      data.writeInt16LE(Math.round((this.right[index] / highest) * peak * 32767), 46 + index * 4);
    }

    const wave = join(temporary, "sound.wav");
    writeFileSync(wave, data);
    mkdirSync(dirname(file), { recursive: true });
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-i", wave, "-map_metadata", "-1", "-fflags", "+bitexact", "-q:a", "6", file]);
  }
}

/** `C5:1.5 D5` to notes with their start and length in beats. `-` is a rest. */
function parse(text, transpose = 0) {
  let beat = 0;

  const notes = text
    .split(/[\s|]+/)
    .filter(Boolean)
    .map((item) => {
      const [name, beats = "1"] = item.split(":");
      const length = Number(beats);
      const start = beat;
      beat += length;
      return { note: name === "-" ? null : midi(name) + transpose, start, length };
    });

  return { notes: notes.filter(({ note }) => note !== null), beats: beat };
}

const CHORDS = { "": [0, 4, 7], m: [0, 3, 7], 7: [0, 4, 10], M7: [0, 4, 7, 11], m7: [0, 3, 7, 10] };

function chord(name, transpose = 0) {
  const [, root, kind] = /^([A-G][#b]?)(M7|m7|m|7)?$/.exec(name);
  return { root: midi(`${root}3`) + transpose, steps: CHORDS[kind ?? ""] };
}

/** One song: the melody once per verse, each verse with its own instruments, on top of a simple accompaniment. */
function song({ bpm, meter, pickup = 0, melody, chords, verses, reverb = 0.5, style }) {
  const beat = 60 / bpm;
  const { beats } = parse(melody);
  const names = chords.split(/[\s|]+/).filter(Boolean);
  const length = names.length * meter;
  if (Math.abs(beats - length) > 0.01) throw new Error(`The melody has ${beats} beats, its chords ${length}`);

  const track = new Track(verses.length * length * beat);

  verses.forEach(({ lead, second, transpose = 0, octave = 0, quiet = false }, verse) => {
    const offset = verse * length;
    const at = (position) => ((offset + position - pickup) * beat + track.left.length / RATE) % (track.left.length / RATE);

    if (lead) {
      for (const { note, start, length: long } of parse(melody, transpose).notes) {
        track.note(lead, note + octave * 12, at(start), long * beat * 0.92, 0.5, -0.1);
        if (second) track.note(second, note + 12 + octave * 12, at(start), long * beat * 0.9, 0.16, 0.35);
      }
    }

    names.forEach((name, bar) => {
      const { root, steps } = chord(name, transpose);
      const start = pickup + bar * meter;
      style({ track, at, root, steps, start, bar, meter, beat, quiet });
    });
  });

  track.reverb(reverb);
  return track;
}

const wrapOctave = (note, lowest) => lowest + ((((note - lowest) % 12) + 12) % 12);

/** Soft chords, a bass note per bar and broken chords above it. */
const gentle =
  ({ jingle = false, arpeggio = "musicBox", density = 2 } = {}) =>
  ({ track, at, root, steps, start, meter, beat, quiet }) => {
    track.note("bass", wrapOctave(root, 36), at(start), meter * beat * 0.9, 0.34);
    for (const step of steps) track.note("pad", wrapOctave(root + step, 53), at(start), meter * beat, 0.09, 0.2);

    for (let index = 0; index < meter * density; index++) {
      const step = steps[[0, 1, 2, 1][index % 4] % steps.length];
      track.note(arpeggio, wrapOctave(root + step, 60) + (index % 4 === 2 ? 12 : 0), at(start + index / density), 0.3, quiet ? 0.2 : 0.11, 0.45);
    }

    if (!jingle) return;
    for (let index = 0; index < meter * 2; index++) track.hit(at(start + index / 2), 0.12, index % 2 === 0 ? 0.035 : 0.016, 30, { pan: -0.4 });
  };

/** Plucked bass and chords in turn. */
const bouncy =
  ({ volume = 0.3 } = {}) =>
  ({ track, at, root, steps, start, meter }) => {
    for (let index = 0; index < meter; index++) {
      if (index % 2 === 0 || meter === 3) {
        if (meter !== 3 || index === 0) track.note("pluck", wrapOctave(root + (index === 2 ? steps[2] : 0), 36), at(start + index), 0.3, volume);
      }
      if (meter === 3 ? index > 0 : index % 2 === 1) {
        for (const step of steps) track.note("pluck", wrapOctave(root + step, 55), at(start + index), 0.2, volume * 0.35, 0.3);
      }
    }
  };

/** What an old game console could do: a busy bass, quick broken chords and noise for drums. */
const chiptune =
  () =>
  ({ track, at, root, steps, start, meter, beat, quiet }) => {
    for (let index = 0; index < meter * 2; index++) {
      const length = (beat / 2) * 0.8;
      track.note("triangle", wrapOctave(root, 36) + (index % 2) * 12, at(start + index / 2), length, 0.3);
      track.hit(at(start + index / 2), 0.06, index % 4 === 2 ? 0.16 : 0.04, index % 4 === 2 ? 35 : 90);
    }
    for (let index = 0; index < meter * 4; index++) {
      track.note("square", wrapOctave(root + steps[index % steps.length], 60), at(start + index / 4), (beat / 4) * 0.7, quiet ? 0.14 : 0.07, 0.4);
    }
  };

/** A relaxed dance beat under wide chords. Without the beat when `quiet`. */
const nightDrive =
  () =>
  ({ track, at, root, steps, start, meter, beat, quiet }) => {
    for (const step of steps) track.note("pad", wrapOctave(root + step, 53), at(start), meter * beat, 0.11, 0.2);

    for (let index = 0; index < meter * 2; index++) {
      const step = steps[[0, 2, 1, 2][index % 4]];
      track.note("synth", wrapOctave(root + step, 60), at(start + index / 2), 0.16, 0.1, index % 2 ? 0.5 : -0.5);
    }

    if (quiet) {
      track.note("bass", wrapOctave(root, 36), at(start), meter * beat * 0.9, 0.3);
      return;
    }

    for (let index = 0; index < meter; index++) {
      let phase = 0;
      track.add(at(start + index), 0.22, 0, (t) => {
        phase += (2 * Math.PI * (46 + 90 * Math.exp(-35 * t))) / RATE;
        return Math.sin(phase) * Math.exp(-14 * t) * 0.45;
      });
      track.note("bass", wrapOctave(root, 36), at(start + index + 0.5), beat * 0.35, 0.32);
      track.hit(at(start + index + 0.5), 0.07, 0.035, 55, { pan: 0.25 });
      if (index % 2 === 1) track.hit(at(start + index), 0.16, 0.07, 26, { pan: -0.1 });
    }
  };

/** A guitar whose strings are picked one by one. */
const fingerpicked =
  () =>
  ({ track, at, root, steps, start, meter, beat, quiet }) => {
    track.note("bass", wrapOctave(root, 36), at(start), meter * beat * 0.8, 0.2);
    for (const step of steps) track.note("pad", wrapOctave(root + step, 53), at(start), meter * beat, 0.035, 0.2);

    [0, 2, 1, 2, 0, 2, 1, 2].slice(0, meter * 2).forEach((step, index) => {
      const note = index % 4 === 0 ? wrapOctave(root + (index ? steps[2] : 0), 43) : wrapOctave(root + steps[step], 55);
      track.note("pluck", note, at(start + index / 2), 0.3, quiet ? 0.2 : 0.14, 0.3);
    });
  };

/** The bossa nova of a very slow elevator. */
const elevator =
  () =>
  ({ track, at, root, steps, start, meter, beat }) => {
    for (const [position, step] of [
      [0, 0],
      [1.5, 2],
      [2, 2],
      [3.5, 0],
    ]) {
      track.note("bass", wrapOctave(root + steps[step], 36), at(start + position), beat * 0.45, 0.34);
    }

    for (const position of [0, 1, 2.5]) {
      for (const step of steps) track.note("felt", wrapOctave(root + step, 53), at(start + position), 0.2, 0.07, 0.25);
    }

    for (let index = 0; index < meter * 2; index++) track.hit(at(start + index / 2), 0.08, index % 2 ? 0.02 : 0.035, 45, { pan: -0.35 });
  };

const GOING_NOWHERE = `
  E5:1.5 G5:.5 B5 A5 | G5:3 E5 | F5:1.5 A5:.5 C6 B5 | A5:4 | D5:1.5 F5:.5 A5 G5 | F5:3 D5 | E5:.5 F5:.5 G5 B4 D5 | C5:3 -`;

const PIXEL_QUEST = `
  E5:.5 G5:.5 C6 B5:.5 G5:.5 E5 | D5:.5 G5:.5 B5 A5:.5 G5:.5 D5 | C5:.5 E5:.5 A5 G5:.5 E5:.5 C5 | A4:.5 C5:.5 F5:1.5 E5:.5 D5 |
  E5:.5 G5:.5 C6 D6:.5 C6:.5 G5 | B5:.5 A5:.5 G5 D5:2 | A5:.5 G5:.5 F5 A5 C6 | B5:3 - |
  C6:1.5 B5:.5 A5 E5 | G5:1.5 F5:.5 E5 B4 | A5:.5 F5:.5 A5 C6 F5 | G5:.5 E5:.5 G5 C6 E5 |
  F5:.5 G5:.5 A5 F5 C5 | D5:.5 E5:.5 F5 G5 B5 | C6:2 G5 E5 | C5:3 -`;

const FIRESIDE = `
  A5:2 C6 G5 | E5:3 D5 | F5:2 A5 E5 | C5:4 | A4 C5 E5:2 | G5:2 D5:2 | F5:1.5 E5:.5 D5:2 | B4:3 - |
  C5:2 E5 G5 | B5:3 A5 | A5:1.5 G5:.5 E5:2 | G5:4 | F5 A5 C6:2 | B5:2 G5:2 | A5:1.5 E5:.5 C5:2 | D5:3 -`;

const DRIFTING = `
  F#5:2 A5:2 | -:2 D6:2 | B5:3 A5 | -:2 E5:2 | F#5:2 C#6:2 | - A5:3 | B5:2 F#5:2 | D5:3 -`;

const JINGLE_BELLS = `
  G4 E5 D5 C5 | G4:3 G4:.5 G4:.5 | G4 E5 D5 C5 | A4:4 | A4 F5 E5 D5 | B4:4 | G5 G5 F5 D5 | E5:4 |
  G4 E5 D5 C5 | G4:4 | G4 E5 D5 C5 | A4:4 | A4 F5 E5 D5 | G5 G5 G5 G5 | A5 G5 F5 D5 | C5:2 G5:2 |
  E5 E5 E5:2 | E5 E5 E5:2 | E5 G5 C5:1.5 D5:.5 | E5:4 | F5 F5 F5:1.5 F5:.5 | F5 E5 E5 E5:.5 E5:.5 | E5 D5 D5 E5 | D5:2 G5:2 |
  E5 E5 E5:2 | E5 E5 E5:2 | E5 G5 C5:1.5 D5:.5 | E5:4 | F5 F5 F5:1.5 F5:.5 | F5 E5 E5 E5:.5 E5:.5 | G5 G5 F5 D5 | C5:4`;

const MERRY_CHRISTMAS = `
  G4 | C5 C5:.5 D5:.5 C5:.5 B4:.5 | A4 A4 A4 | D5 D5:.5 E5:.5 D5:.5 C5:.5 | B4 G4 G4 | E5 E5:.5 F5:.5 E5:.5 D5:.5 | C5 A4 G4:.5 G4:.5 | A4 D5 B4 | C5:2
  G4 | C5 C5 C5 | B4:2 B4 | C5 B4 A4 | G4:2 D5 | E5 D5 C5 | G5 G4 G4:.5 G4:.5 | A4 D5 B4 | C5:2`;

const SILENT_NIGHT = `
  G4:1.5 A4:.5 G4 | E4:3 | G4:1.5 A4:.5 G4 | E4:3 | D5:2 D5 | B4:3 | C5:2 C5 | G4:3 |
  A4:2 A4 | C5:1.5 B4:.5 A4 | G4:1.5 A4:.5 G4 | E4:3 | A4:2 A4 | C5:1.5 B4:.5 A4 | G4:1.5 A4:.5 G4 | E4:3 |
  D5:2 D5 | F5:1.5 D5:.5 B4 | C5:3 | E5:3 | C5:1.5 G4:.5 E4 | G4:1.5 F4:.5 D4 | C4:3 | -:3`;

const MIDNIGHT_SKYLINE = `
  E5:1.5 G5:.5 A5:2 | - G5:.5 E5:.5 C5:2 | D5:1.5 E5:.5 G5:2 | D5:3 - | E5:1.5 G5:.5 A5:2 | C6:1.5 A5:.5 G5:2 | E5:1.5 D5:.5 C5 E5 | D5:3 - |
  A5:1.5 B5:.5 C6:2 | A5:1.5 G5:.5 F5:2 | G5:1.5 E5:.5 C5 E5 | D5:2 G5:2 | A5:1.5 B5:.5 C6 E5 | F5:1.5 A5:.5 G5 F5 | E5:2 D5 C5 | D5:3 -`;

const CLOVER_FIELDS = `
  D5 G5:1.5 A5:.5 B5 | G5:3 E5 | D5 G5 B5:1.5 A5:.5 | A5:3 - | G5 B5:1.5 D6:.5 B5 | E5:1.5 G5:.5 E5:2 | D5 G5 B5 G5 | A5:3 - |
  E5 G5 C6:1.5 B5:.5 | B5:2 G5:2 | C5 E5 A5:1.5 G5:.5 | F#5:3 D5 | G5 B5 D6 B5 | E5:1.5 G5:.5 B5:2 | A5:1.5 G5:.5 F#5 A5 | G5:3 -`;

const HAPPY_BIRTHDAY = `
  C4:.75 C4:.25 | D4 C4 F4 | E4:2 C4:.75 C4:.25 | D4 C4 G4 | F4:2 C4:.75 C4:.25 | C5 A4 F4 | E4 D4 Bb4:.75 Bb4:.25 | A4 F4 G4 | F4:2`;

/** Grieg's Mountain King: the same theme three times, faster and louder each time. */
function mountainKing() {
  const low =
    "B3:.5 C#4:.5 D4:.5 E4:.5 F#4:.5 D4:.5 F#4 | F4:.5 C#4:.5 F4 E4:.5 C4:.5 E4 | B3:.5 C#4:.5 D4:.5 E4:.5 F#4:.5 D4:.5 F#4:.5 B4:.5 | A4:.5 F#4:.5 D4:.5 F#4:.5 A4:2";
  const high = "F#4:.5 G#4:.5 A#4:.5 B4:.5 C#5:.5 A#4:.5 C#5 | D5:.5 A#4:.5 D5 C#5:.5 A#4:.5 C#5 | F#4:.5 G#4:.5 A#4:.5 B4:.5 C#5:.5 A#4:.5 C#5 | D5:.5 A#4:.5 D5 C#5:2";
  const { notes, beats } = parse([low, low, high, high, low, low].join(" "));
  const tempos = [112, 132, 156];
  const track = new Track(tempos.reduce((sum, bpm) => sum + ((beats + 4) * 60) / bpm, 0));
  let offset = 0;

  tempos.forEach((bpm, round) => {
    const beat = 60 / bpm;
    const volume = 0.3 + round * 0.1;

    for (const { note, start, length } of notes) {
      track.note("pluck", note - 12 + Math.min(round, 1) * 12, offset + start * beat, length * beat * 0.5, volume, -0.15);
      if (round > 0) track.note("musicBox", note + 12, offset + start * beat, length * beat * 0.5, 0.1 * round, 0.4);
    }

    for (let index = 0; index < beats; index++) {
      const major = index >= 32 && index < 64;
      track.note("pluck", (major ? 42 : 35) + (index % 2) * 7, offset + index * beat, 0.2, volume * 0.9, 0.1);
      if (round === 2) track.hit(offset + (index + 0.5) * beat, 0.08, 0.03, 45, { pan: 0.5 });
    }

    // A cold wind between two rounds
    track.add(offset + beats * beat, 4 * beat, 0, (t) => Math.sin(2 * Math.PI * (220 + 60 * Math.sin(t * 2)) * t) * envelope(t, 3.2 * beat, 0.6, 0.8 * beat) * 0.05);
    offset += (beats + 4) * beat;
  });

  track.reverb(0.8);
  return track;
}

const MUSIC = {
  "april-fools": {
    "going-nowhere": () =>
      song({
        bpm: 112,
        meter: 4,
        melody: GOING_NOWHERE,
        chords: "CM7 Am7 FM7 FM7 Dm7 Dm7 G7 CM7",
        verses: [{ lead: "marimba" }, { lead: "kazoo", octave: -1 }, { lead: "marimba", second: "flute" }, { lead: "kazoo", octave: -1, transpose: 1 }],
        reverb: 0.35,
        style: elevator(),
      }),
  },
  retro: {
    "pixel-quest": () =>
      song({
        bpm: 132,
        meter: 4,
        melody: PIXEL_QUEST,
        chords: "C G Am F C G F G Am Em F C F G C C",
        verses: [{ lead: "square" }, { lead: "triangle", octave: 1 }, { quiet: true }, { lead: "square", transpose: 2 }],
        reverb: 0.12,
        style: chiptune(),
      }),
  },
  cozy: {
    fireside: () =>
      song({
        bpm: 72,
        meter: 4,
        melody: FIRESIDE,
        chords: "FM7 Em7 Dm7 CM7 FM7 Em7 Dm7 G7 Am7 Em7 FM7 CM7 Dm7 Em7 FM7 G7",
        verses: [{ lead: "felt" }, { lead: "marimba", second: "felt" }, { quiet: true }],
        reverb: 0.5,
        style: gentle({ arpeggio: "felt", density: 1 }),
      }),
  },
  stargazer: {
    drifting: () =>
      song({
        bpm: 54,
        meter: 4,
        melody: DRIFTING,
        chords: "DM7 Bm7 GM7 A7 DM7 F#m7 GM7 GM7",
        verses: [{ lead: "glass" }, { quiet: true }, { lead: "glass", second: "flute" }, { lead: "glass", octave: -1 }],
        reverb: 1,
        style: gentle({ arpeggio: "glass", density: 1 }),
      }),
  },
  christmas: {
    "jingle-bells": () =>
      song({
        bpm: 176,
        meter: 4,
        melody: JINGLE_BELLS,
        chords: "C C C F F G G C C C C F F G G C C C C C F C D7 G C C C C F C G C",
        verses: [{ lead: "musicBox" }, { lead: "bell", second: "musicBox", transpose: 2 }],
        style: gentle({ jingle: true, arpeggio: "pluck", density: 1 }),
      }),
    "merry-christmas": () =>
      song({
        bpm: 152,
        meter: 3,
        pickup: 1,
        melody: MERRY_CHRISTMAS,
        chords: "C F D7 G Em Am G C C G D7 G C C G C",
        verses: [{ lead: "musicBox" }, { lead: "flute", second: "musicBox" }, { quiet: true }, { lead: "bell", transpose: 2 }],
        style: gentle({ jingle: true, density: 1 }),
      }),
    "silent-night": () =>
      song({
        bpm: 84,
        meter: 3,
        melody: SILENT_NIGHT,
        chords: "C C C C G G C C F F C C F F C C G G C C C G C C",
        verses: [
          { lead: "musicBox", octave: 1 },
          { lead: "flute", second: "musicBox" },
        ],
        reverb: 0.8,
        style: gentle(),
      }),
  },
  "new-year": {
    "midnight-skyline": () =>
      song({
        bpm: 104,
        meter: 4,
        melody: MIDNIGHT_SKYLINE,
        chords: "Am7 FM7 C G Am7 FM7 C G Am7 FM7 C G Am7 FM7 C G",
        verses: [{ quiet: true }, { lead: "synth", octave: -1 }, {}, { lead: "synth", octave: -1, second: "glass" }],
        reverb: 0.5,
        style: nightDrive(),
      }),
  },
  halloween: { "mountain-king": mountainKing },
  easter: {
    "clover-fields": () =>
      song({
        bpm: 88,
        meter: 4,
        melody: CLOVER_FIELDS,
        chords: "G CM7 G D Em7 CM7 G D CM7 G Am7 D Em7 CM7 D G",
        verses: [{ lead: "felt" }, { quiet: true }, { lead: "felt", octave: -1, second: "marimba" }],
        reverb: 0.4,
        style: fingerpicked(),
      }),
  },
  birthday: {
    "happy-birthday": () =>
      song({
        bpm: 126,
        meter: 3,
        pickup: 1,
        melody: HAPPY_BIRTHDAY,
        chords: "F C C F F Bb F F",
        verses: [
          { lead: "musicBox", octave: 1 },
          { quiet: true },
          { lead: "pluck", second: "musicBox", transpose: 2 },
          { quiet: true, transpose: 2 },
          { lead: "flute", second: "bell" },
          { quiet: true },
        ],
        style: bouncy(),
      }),
  },
};

/** A few notes after each other, as `[name, start in seconds]`. */
function chime(instrument, notes, { seconds = 1.6, reverb = 0.4, bells = false } = {}) {
  const track = new Track(seconds + 0.6);
  for (const [name, start] of notes) track.note(instrument, midi(name), start, 0.2, 0.5);
  if (bells) for (let index = 0; index < 8; index++) track.hit(index * 0.11, 0.1, index % 2 ? 0.05 : 0.11, 28);
  track.reverb(reverb);
  return track;
}

function firework() {
  const track = new Track(2.6);
  let phase = 0;
  track.add(0, 0.75, -0.2, (t) => {
    phase += (2 * Math.PI * (700 + 1500 * (t / 0.75) ** 1.5)) / RATE;
    return Math.sin(phase) * envelope(t, 0.7, 0.08, 0.05) * 0.16;
  });
  track.hit(0.85, 1.4, 1.6, 4.5, { low: true });
  for (let index = 0; index < 34; index++) track.hit(1.05 + index * 0.03 + noise() * 0.02, 0.05, 0.13 * (1 - index / 36), 90, { pan: noise() * 0.8 });
  track.reverb(0.3);
  return track;
}

/** A small firework far away: a soft pop and a few crackles. */
function fireworkPop() {
  const track = new Track(0.45);
  let phase = 0;
  track.add(0, 0.09, 0, (t) => {
    phase += (2 * Math.PI * (130 + 420 * Math.exp(-60 * t))) / RATE;
    return Math.sin(phase) * Math.exp(-45 * t) * 0.7;
  });
  track.hit(0, 0.12, 1.6, 40, { low: true });
  for (let index = 0; index < 9; index++) track.hit(0.06 + index * 0.028 + noise() * 0.01, 0.03, 0.2 * (1 - index / 10), 130, { pan: noise() * 0.7 });
  return track;
}

function spookyGhost() {
  const track = new Track(2.4);
  let phase = 0;
  track.add(0, 1.7, 0, (t) => {
    phase += (2 * Math.PI * (330 + 190 * Math.sin((t / 1.7) * Math.PI) + 9 * Math.sin(t * 38))) / RATE;
    return Math.sin(phase) * envelope(t, 1.4, 0.25, 0.3) * 0.3;
  });
  track.reverb(0.9);
  return track;
}

function partyHorn() {
  const track = new Track(1.6);
  let phase = 0;
  track.add(0, 0.7, 0, (t) => {
    phase += (2 * Math.PI * (t < 0.18 ? 390 + t * 900 : 552 + 10 * Math.sin(t * 60))) / RATE;
    let value = 0;
    for (let harmonic = 1; harmonic <= 7; harmonic++) value += Math.sin(phase * harmonic) / harmonic;
    return value * envelope(t, 0.62, 0.02, 0.06) * 0.2;
  });
  for (let index = 0; index < 26; index++) track.hit(0.1 + index * 0.025, 0.04, 0.1 * (1 - index / 28), 90, { pan: noise() * 0.8 });
  track.reverb(0.3);
  return track;
}

function birds() {
  const track = new Track(1.5);
  for (const [start, from, to] of [
    [0, 2600, 3500],
    [0.14, 3300, 2700],
    [0.3, 2800, 3900],
    [0.42, 2900, 3800],
    [0.54, 3000, 3700],
  ]) {
    let phase = 0;
    track.add(start, 0.1, 0.2, (t) => {
      phase += (2 * Math.PI * (from + (to - from) * (t / 0.1))) / RATE;
      return Math.sin(phase) * envelope(t, 0.07, 0.01, 0.03) * 0.3;
    });
  }
  track.reverb(0.5);
  return track;
}

/** The clack of a keyboard: a click when the key lands, and a softer one when it comes back up. */
function keys(strokes, { deep = 1, seconds = 0.35, ring = null } = {}) {
  const track = new Track(seconds);
  for (const [start, volume] of strokes) {
    const pan = noise() * 0.25;
    track.hit(start, 0.05, 0.9 * volume, 170, { pan });
    track.add(start, 0.09, pan, (t) => (Math.sin(2 * Math.PI * 310 * deep * t) * 0.7 + Math.sin(2 * Math.PI * 1240 * deep * t) * 0.35) * Math.exp(-75 * t) * volume);
    track.hit(start + 0.07, 0.03, 0.3 * volume, 220, { pan });
  }
  // The bell of a typewriter
  if (ring) track.note("bell", midi("E7"), ring, 0.2, 0.35);
  return track;
}

/** A tone that slides from one pitch to another, like an old arcade machine. */
function slide(from, to, seconds) {
  const track = new Track(seconds + 0.1);
  let phase = 0;
  track.add(0, seconds, 0, (t) => {
    phase += (from * (to / from) ** (t / seconds)) / RATE;
    return (phase % 1 < 0.25 ? 1 : -1) * envelope(t, seconds - 0.04, 0.003, 0.04) * 0.4;
  });
  return track;
}

/** A tone whose pitch and loudness follow functions of the time, from 0 to 1. */
function glide(seconds, pitch, { harmonics = 1, volume = () => 1, attack = 0.005, release = 0.03 } = {}) {
  const track = new Track(seconds + 0.15);
  let phase = 0;
  track.add(0, seconds, 0, (t) => {
    phase += (2 * Math.PI * pitch(t / seconds)) / RATE;
    let value = 0;
    for (let harmonic = 1; harmonic <= harmonics; harmonic++) value += Math.sin(phase * harmonic) / harmonic;
    return value * volume(t / seconds) * envelope(t, seconds - release, attack, release) * 0.4;
  });
  return track;
}

function sadTrombone() {
  const track = new Track(2);
  [
    ["D4", 0, 0.2],
    ["C#4", 0.24, 0.2],
    ["C4", 0.48, 0.2],
    ["B3", 0.72, 0.95],
  ].forEach(([name, start, length], index) => {
    const base = frequency(midi(name));
    let phase = 0;
    track.add(start, length + 0.06, 0, (t) => {
      const wobble = index === 3 ? 1 - 0.05 * t + 0.022 * Math.sin(2 * Math.PI * 5.5 * t) : 1;
      phase += (2 * Math.PI * base * wobble) / RATE;
      let value = 0;
      for (let harmonic = 1; harmonic <= 8; harmonic++) value += (Math.sin(phase * harmonic) / harmonic) * (harmonic < 4 ? 1 : 0.6);
      return value * envelope(t, length, 0.04, 0.06) * 0.3;
    });
  });
  track.reverb(0.25);
  return track;
}

function explosion() {
  const track = new Track(1.9);
  track.hit(0, 1.6, 2.2, 3.2, { low: true });
  track.hit(0, 0.3, 0.5, 14);
  track.reverb(0.3);
  return track;
}

function hiss() {
  const track = new Track(1.7);
  track.add(0, 1.6, 0, (t) => noise() * (0.25 + 0.75 * (t / 1.6)) * envelope(t, 1.5, 0.08, 0.08) * 0.4);
  return track;
}

/** Peak of each sound, close to those of the default pack. Sounds that are heard all the time are softer. */
const LOUDNESS = { click: 0.2, hover: 0.08, hiss: 0.1, "new-year/hover": 0.14 };
const DEFAULT_LOUDNESS = 0.28;
/** Square waves sound much louder than others with the same peak. */
const PACK_LOUDNESS = { retro: 0.5 };

const SOUNDS = {
  "april-fools": {
    // A mouth that says "pop"
    click: () => glide(0.07, (t) => 320 + 900 * t * t, { volume: (t) => 1 - t * 0.5 }),
    hover: () => glide(0.05, (t) => 500 + 900 * t * t, { volume: (t) => 1 - t * 0.5 }),
    success: () =>
      chime(
        "kazoo",
        [
          ["G4", 0],
          ["C5", 0.16],
          ["E5", 0.32],
          ["G5", 0.48],
          ["E5", 0.68],
          ["G5", 0.84],
        ],
        { seconds: 1.2, reverb: 0.15 },
      ),
    error: sadTrombone,
    // A rubber duck
    notification: () => glide(0.28, (t) => (t < 0.45 ? 950 + 500 * t : 820 - 250 * t), { harmonics: 6, volume: (t) => (Math.abs(t - 0.45) < 0.06 ? 0.1 : 1) }),
    // A slide whistle
    launch: () => glide(1, (t) => 480 * 4 ** (t < 0.35 ? 0.35 - t : (t - 0.35) * 1.5), { harmonics: 2, attack: 0.03, release: 0.06 }),
    hiss,
    explosion,
    achievement: () =>
      chime(
        "kazoo",
        [
          ["C5", 0],
          ["C5", 0.14],
          ["F5", 0.28],
        ],
        { seconds: 0.7, reverb: 0.15 },
      ),
  },
  retro: {
    click: () => chime("square", [["E6", 0]], { seconds: 0.1, reverb: 0 }),
    hover: () => chime("triangle", [["B5", 0]], { seconds: 0.1, reverb: 0 }),
    success: () =>
      chime(
        "square",
        [
          ["C5", 0],
          ["E5", 0.08],
          ["G5", 0.16],
          ["C6", 0.24],
        ],
        { seconds: 0.5, reverb: 0.1 },
      ),
    error: () => slide(330, 82, 0.35),
    notification: () =>
      chime(
        "square",
        [
          ["B5", 0],
          ["E6", 0.08],
        ],
        { seconds: 0.4, reverb: 0.1 },
      ),
    launch: () => slide(110, 1760, 0.7),
  },
  cozy: {
    click: () => chime("marimba", [["G5", 0]], { seconds: 0.3, reverb: 0.1 }),
    hover: () => chime("marimba", [["D5", 0]], { seconds: 0.3, reverb: 0.1 }),
    success: () =>
      chime("marimba", [
        ["C5", 0],
        ["G5", 0.1],
        ["E6", 0.2],
      ]),
    error: () =>
      chime(
        "marimba",
        [
          ["E4", 0],
          ["Eb4", 0.14],
        ],
        { seconds: 0.8 },
      ),
    notification: () =>
      chime("felt", [
        ["E5", 0],
        ["A5", 0.16],
      ]),
    launch: () =>
      chime(
        "felt",
        [
          ["F4", 0],
          ["A4", 0.12],
          ["C5", 0.24],
          ["E5", 0.36],
          ["G5", 0.48],
        ],
        { seconds: 2.4 },
      ),
  },
  stargazer: {
    click: () => chime("glass", [["A6", 0]], { seconds: 0.5, reverb: 0.3 }),
    hover: () => chime("glass", [["E6", 0]], { seconds: 0.4, reverb: 0.3 }),
    success: () =>
      chime(
        "glass",
        [
          ["D6", 0],
          ["F#6", 0.09],
          ["A6", 0.18],
          ["C#7", 0.27],
        ],
        { reverb: 0.9 },
      ),
    error: () =>
      chime(
        "glass",
        [
          ["D5", 0],
          ["Ab4", 0.16],
        ],
        { reverb: 0.8 },
      ),
    notification: () =>
      chime(
        "glass",
        [
          ["A6", 0],
          ["D6", 0.15],
        ],
        { reverb: 0.9 },
      ),
    launch: () =>
      chime(
        "glass",
        [
          ["D4", 0],
          ["A4", 0.15],
          ["D5", 0.3],
          ["F#5", 0.45],
          ["A5", 0.6],
          ["D6", 0.75],
        ],
        { seconds: 3, reverb: 1 },
      ),
  },
  mechanical: {
    click: () => keys([[0, 1]]),
    hover: () => keys([[0, 1]], { deep: 1.5, seconds: 0.2 }),
    success: () =>
      keys(
        [
          [0, 0.7],
          [0.1, 0.8],
          [0.19, 1],
        ],
        { seconds: 1.8, ring: 0.3 },
      ),
    error: () =>
      keys(
        [
          [0, 1],
          [0.09, 1],
        ],
        { deep: 0.45, seconds: 0.4 },
      ),
    notification: () => keys([], { seconds: 1.8, ring: 0.01 }),
    launch: () =>
      keys(
        [
          [0, 0.7],
          [0.09, 0.9],
          [0.16, 0.7],
          [0.27, 0.9],
          [0.34, 0.8],
          [0.43, 0.7],
          [0.54, 0.9],
          [0.72, 1],
        ],
        { seconds: 2.6, ring: 0.95 },
      ),
  },
  christmas: {
    success: () =>
      chime("bell", [
        ["C6", 0],
        ["E6", 0.1],
        ["G6", 0.2],
        ["C7", 0.3],
      ]),
    notification: () =>
      chime("bell", [
        ["G5", 0],
        ["E6", 0.16],
      ]),
    launch: () =>
      chime(
        "musicBox",
        [
          ["E5", 0],
          ["E5", 0.22],
          ["E5", 0.44],
          ["E5", 0.88],
          ["G5", 1.1],
          ["C5", 1.32],
          ["D5", 1.54],
          ["E5", 1.65],
        ],
        { seconds: 2.4, bells: true },
      ),
  },
  "new-year": {
    success: () =>
      chime("bell", [
        ["F5", 0],
        ["A5", 0.09],
        ["C6", 0.18],
        ["F6", 0.27],
      ]),
    notification: () =>
      chime("bell", [
        ["C6", 0],
        ["F6", 0.14],
      ]),
    launch: firework,
    hover: fireworkPop,
  },
  halloween: {
    success: () =>
      chime(
        "musicBox",
        [
          ["B4", 0],
          ["D5", 0.11],
          ["F5", 0.22],
          ["A#5", 0.33],
        ],
        { reverb: 0.8 },
      ),
    notification: () =>
      chime(
        "pluck",
        [
          ["F#5", 0],
          ["C5", 0.16],
        ],
        { reverb: 0.9 },
      ),
    launch: spookyGhost,
  },
  easter: {
    success: () =>
      chime("musicBox", [
        ["E5", 0],
        ["G#5", 0.09],
        ["B5", 0.18],
        ["E6", 0.27],
      ]),
    notification: birds,
    launch: () =>
      chime(
        "pluck",
        [
          ["E5", 0],
          ["G#5", 0.16],
          ["G#5", 0.32],
          ["G#5", 0.48],
          ["F#5", 0.64],
          ["E5", 0.72],
          ["B5", 0.8],
        ],
        { seconds: 1.8 },
      ),
  },
  birthday: {
    success: () =>
      chime("musicBox", [
        ["F5", 0],
        ["A5", 0.08],
        ["C6", 0.16],
        ["F6", 0.24],
        ["A6", 0.32],
      ]),
    notification: () =>
      chime("bell", [
        ["A5", 0],
        ["C6", 0.12],
      ]),
    launch: partyHorn,
  },
};

const temporary = mkdtempSync(join(tmpdir(), "kable-sounds-"));

try {
  const chosen = process.argv.slice(2);

  for (const pack of Object.keys(SOUNDS).filter((name) => chosen.length === 0 || chosen.includes(name))) {
    const music = Object.entries(MUSIC[pack] ?? {});
    const loudness = PACK_LOUDNESS[pack] ?? 1;
    const folder = join(OUTPUT, pack);
    for (const [name, create] of music) create().save(join(folder, "music", `${name}.mp3`), pack === "retro" ? 0.35 : 0.5);
    for (const [name, create] of Object.entries(SOUNDS[pack]))
      create().save(join(folder, `${name}.mp3`), (LOUDNESS[`${pack}/${name}`] ?? LOUDNESS[name] ?? DEFAULT_LOUDNESS) * loudness);

    const manifest = {
      name: pack,
      version: "1.0.0",
      author: "Kable",
      sounds: Object.fromEntries(Object.keys(SOUNDS[pack]).map((name) => [name, `${name}.mp3`])),
      music: music.length > 0 ? { menu: music.map(([name]) => `music/${name}.mp3`) } : {},
    };
    writeFileSync(join(folder, "soundpack.json"), `${JSON.stringify(manifest, null, 2)}\n`);
    console.log(`Wrote ${folder}`);
  }
} finally {
  rmSync(temporary, { recursive: true });
}
