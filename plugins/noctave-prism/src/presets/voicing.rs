//! Layer voicings in the stable order of the host's program list.
//! Columns: C spectrum, semitones, level %, position %, contour %, onset pitch st.
//! A negative contour gives a strike, a positive contour fades the layer in.
// Tenth-dB offsets from the 48 kHz showcase, with a peak ceiling on
// percussive sounds. Fixed gains preserve velocity and note dynamics.
#[rustfmt::skip]
pub(super) const TRIM_DB10:[i8;256]=[
    5, 23, 22, -4, -2, 4, 0, -15, 29, 52, 33, 16, 30, 18, 11, 7,
    18, 27, 10, 22, -22, 1, 15, -4, 44, 70, 70, 36, 22, 21, 24, 31,
    18, 16, 3, 11, 3, -4, 1, -7, 32, 44, 70, 39, 43, 31, 28, 9,
    19, 59, 17, 19, 70, 23, 11, 39, 70, 70, 70, 49, 45, 39, 31, 16,
    9, 3, 10, 5, 30, 20, 42, 19, 13, 69, 4, 23, 11, 9, 19, 27,
    0, 8, 27, 34, 10, 30, 22, 8, 26, 56, 45, 45, 38, 49, 20, 48,
    50, 22, 39, 25, 15, 23, 24, 16, 45, 26, 62, 23, 53, 10, 56, 25,
    14, 47, 16, -67, -11, 40, -9, 38, 42, 25, -53, 39, -14, 40, -48, -32,
    -20, 44, -2, 14, 31, 2, -15, 28, 20, 54, 43, 46, 70, 4, 52, 17,
    25, 5, 37, 49, 28, 30, 32, 32, 24, 41, 19, -5, 46, 70, 52, -7,
    -7, 10, 5, -25, 6, 26, -3, 5, 0, 48, 0, -26, -22, 9, -62, 48,
    -2, 13, 11, -3, 20, 14, -4, -10, 18, 52, 5, 38, 12, 22, 9, 28,
    4, 24, 48, 11, 27, -6, 37, 8, 33, 45, 27, 18, 6, 49, 5, 18,
    1, 4, -2, 21, -27, 5, 26, -14, 3, -22, -8, -38, -13, 31, -1, -10,
    0, -35, 31, -6, -4, -21, 24, -5, 55, -20, 70, -13, 32, 70, 70, 48,
    70, -5, 47, 54, -20, 26, 17, 64, 41, 69, 68, 1, -6, 64, 33, -43,
];
#[rustfmt::skip]
pub(super) const VOICES:[[i16;6];256]=[
    [5, 0, 47, 76, -74, 11], // Carbon Sub
    [3, 12, 56, 27, -92, 9], // Cold Piston
    [9, 0, 67, 62, -23, 4], // Grit Rail
    [2, 0, 83, 34, 32, 3], // Vowel Engine
    [1, 0, 69, 53, 17, 0], // Concrete Reese
    [8, 19, 73, 32, -98, 2], // Wire Pick
    [0, 12, 55, 48, -62, 6], // Night Stab
    [10, 0, 61, 11, 26, 5], // Low Current
    [0, 0, 74, 74, 8, -1], // Pale Comet
    [6, 12, 50, 43, -22, -1], // Chrome Bow
    [9, 12, 52, 55, -42, 1], // Thread Cutter
    [7, 0, 61, 66, 52, -1], // Copper Pipe
    [8, 12, 49, 45, 28, 0], // Hollow Ladder
    [2, 0, 63, 17, 41, -1], // Helium Voice
    [0, 12, 57, 81, -17, 0], // Ion Blade
    [4, 12, 53, 60, -68, 1], // Frost Flare
    [5, 12, 52, 72, -85, 0], // Window Rhodes
    [8, 12, 57, 34, -96, 1], // Pearl Mallet
    [7, 0, 47, 51, 37, 0], // Paper Organ
    [4, 12, 44, 26, -93, 0], // Porcelain Tines
    [8, 0, 55, 21, 25, 0], // Old Reed Hall
    [5, 0, 48, 67, 58, 0], // Soft Mantle
    [10, 12, 47, 25, -73, 0], // Vapor Celeste
    [6, 12, 39, 64, -95, 1], // Canvas Piano
    [8, 12, 58, 41, -97, 1], // Nylon Spark
    [9, 0, 73, 62, -68, 3], // Snap Prism
    [3, 12, 42, 23, -86, 1], // Copper Zither
    [4, 19, 41, 27, -56, 1], // Pocket Bell
    [10, 0, 62, 55, -98, 3], // Glass Drip
    [5, 12, 65, 67, -87, 1], // Cork Strings
    [7, 12, 52, 64, -58, 0], // Violet Chime
    [11, 12, 47, 27, -98, 1], // Tin Rain
    [2, 0, 55, 19, 84, 0], // Glacier Choir
    [5, 12, 59, 76, 76, 0], // Satin Horizon
    [8, 0, 42, 57, 49, 0], // Blue Silt
    [7, 12, 53, 61, 73, 0], // Lumen Drift
    [4, 19, 33, 42, -64, 0], // Angel Wire
    [0, 0, 53, 78, 71, 0], // Brass Fog
    [6, 12, 47, 38, 64, 0], // Orbit Cloth
    [11, 12, 35, 41, 87, 0], // White Iridescence
    [0, 0, 78, 66, 12, 0], // Neon Gate
    [2, 0, 55, 39, 52, 0], // Liquid Gear
    [9, 12, 62, 38, -33, 1], // Serrated Clock
    [6, 0, 73, 44, 11, 0], // Pilot Sequence
    [3, 12, 48, 27, -66, 1], // Steam Trigger
    [4, 12, 55, 61, 37, 0], // Glass Conveyor
    [10, 12, 44, 23, 64, 0], // Air Scanner
    [5, 0, 73, 85, 64, 0], // Signal Tides
    [11, 12, 43, 77, 73, 0], // Dust Aperture
    [3, -12, 59, 36, 22, 1], // Distant Machinery
    [2, 0, 72, 54, 67, 0], // Hologram Voices
    [4, 19, 41, 16, -71, 1], // Chilled Contact
    [9, 0, 52, 27, 75, 0], // Rusted Vents
    [6, 12, 47, 69, 74, 0], // Moon Static
    [7, 12, 54, 47, 94, 0], // Silicon Bloom
    [10, -12, 65, 23, 36, 0], // Polar Bore
    [3, 0, 83, 37, -93, 16], // Arc Impact
    [9, 12, 61, 76, -52, -6], // Descent Alarm
    [11, 12, 63, 57, -86, 7], // Particle Burst
    [10, 12, 74, 34, -44, 12], // Radar Scatter
    [2, 0, 69, 56, 57, -3], // Breathing Alloy
    [5, -12, 87, 23, -78, 20], // Magnet Kick
    [6, 12, 55, 71, -98, 12], // Paper Cyberhit
    [1, -12, 73, 63, 46, 3], // Black Satellite
    [1, 0, 78, 19, -27, 5], // Graviton Driver
    [9, 12, 44, 71, 49, 0], // Abyssal Reese
    [9, 0, 74, 36, -37, 2], // Downshift Acid
    [2, 0, 81, 71, -22, 10], // Iron Jaw
    [5, 0, 79, 35, -88, 16], // Shale 808
    [6, 0, 62, 56, 43, 9], // Rumble Circuit
    [3, 12, 42, 15, -97, 4], // Fretwire
    [10, 12, 55, 27, 41, -3], // Plasma Eel
    [2, 0, 58, 22, 36, 1], // Sunken Circuit
    [8, 12, 51, 66, -97, 5], // Frost-Pick Bass
    [11, 0, 75, 27, -44, 8], // Slag Furnace
    [0, 12, 47, 75, -28, 3], // Cinder Octave
    [7, 0, 52, 16, 23, -2], // Bog Signal
    [1, 12, 54, 51, -18, 0], // Tarmac Saw
    [6, 0, 77, 76, -86, 6], // Chrome Fangs
    [9, 0, 71, 81, -53, 8], // Scored Rubber
    [5, 0, 76, 59, -95, 19], // Afterburn Sub
    [3, 12, 58, 31, -47, 7], // Crushed Quartz
    [0, 0, 69, 77, 11, 4], // Neon Overpass
    [6, 12, 52, 35, 53, -1], // Phantom Relay
    [8, 0, 55, 23, -14, 6], // Hollow Freight
    [2, 0, 74, 35, 33, -3], // Vortex Mouth
    [1, 0, 53, 87, -39, 5], // Desert Motor
    [11, 0, 76, 12, -91, 16], // Clutch Drop
    [0, 0, 88, 82, 13, -1], // Halcyon Anthem
    [3, 0, 55, 49, -39, 1], // Iron Comet
    [7, 12, 53, 28, 51, 0], // Solar Laurel
    [2, 0, 66, 16, 37, -1], // Obsidian Cantor
    [9, 0, 71, 61, -18, 1], // Neon Sutra
    [0, 12, 59, 46, -12, 0], // Chrome Rapture
    [1, 0, 68, 23, 11, -2], // Citadel Horn
    [6, 12, 47, 71, -33, 1], // Boreal Needle
    [4, 12, 37, 55, -53, 0], // Polar Beacon
    [9, 0, 65, 68, -23, 1], // Delta Lance
    [10, 0, 64, 29, 28, 0], // Phoenix Spiral
    [8, 12, 38, 17, -25, 0], // Amber Ribbon
    [0, 0, 82, 68, 28, -1], // Perihelion
    [2, 12, 53, 21, 28, 0], // Rift Siren
    [7, 0, 52, 51, 36, 0], // Starbridge Solo
    [1, 12, 55, 61, -38, 0], // Griffin Wing
    [6, 0, 73, 57, -29, 1], // Comet Tail Lead
    [11, 12, 37, 64, -64, 2], // Feral Laser
    [9, 0, 77, 21, 12, -1], // Crimson Monorail
    [0, 0, 81, 90, 46, -1], // Dawn Banner
    [4, 12, 44, 56, -79, 0], // Opal Compass
    [1, 0, 67, 81, 22, -2], // Thunder Loom
    [10, 12, 54, 14, 36, 1], // Glass Jet
    [8, 0, 69, 74, -38, 0], // Kingfisher Hook
    [5, 0, 48, 39, -72, 0], // Orchid Felt
    [4, 12, 54, 52, -57, 1], // Arcade Glass
    [10, 12, 53, 9, -84, 0], // Frosted Tines
    [7, 12, 41, 31, 18, 0], // Circuit Organ
    [6, 0, 53, 22, -63, 0], // Lacquer FM Keys
    [4, 19, 29, 32, -91, 0], // Cedar Chimes
    [8, 0, 41, 29, 12, 0], // Quiet Console
    [4, 12, 53, 72, -38, 0], // Crystal Carillon
    [3, 12, 43, 26, -96, 2], // Basalt Hammer
    [5, 12, 41, 78, -56, 0], // Stillwater Tines
    [7, 0, 57, 82, 18, 0], // Saffron Organ
    [6, 12, 52, 37, -89, 1], // Pewter Dulcimer
    [10, 0, 58, 21, 13, 0], // Tideglass EP
    [8, 12, 74, 12, -97, 2], // Aster Marimba
    [9, 0, 43, 49, -72, 0], // Silver Arcade
    [7, 12, 48, 77, 21, 0], // Chapel Manual
    [5, 0, 53, 87, -37, 0], // Nightline Rhodes
    [4, 12, 45, 29, -75, 0], // Copper Harp
    [6, 0, 67, 71, 12, 0], // Phosphor Keys
    [8, 12, 43, 42, -92, 0], // Clay Mallet
    [10, 0, 54, 29, 31, 0], // Mirrored Bell Keys
    [7, 12, 49, 16, 28, 0], // Mercury Clav
    [4, 19, 34, 74, -85, 0], // Rosewood Duo
    [5, 0, 46, 52, 45, 0], // Halo Celeste
    [4, 12, 53, 54, -64, 0], // Celestial Koto
    [8, 0, 71, 76, -97, 1], // Pixel Staccato
    [6, 12, 54, 35, -86, 1], // Jade Raindrop
    [9, 12, 46, 37, -96, 2], // Gossamer String
    [10, 0, 54, 33, -91, 1], // Spring Ratchet
    [0, 12, 45, 81, -85, 0], // Voltage Pizz
    [8, 12, 53, 19, -99, 1], // Copper Shoal
    [5, 0, 54, 61, -78, 0], // Tension Filament
    [7, 12, 44, 54, -69, 0], // Blue Nylon
    [4, 12, 56, 73, -85, 1], // Silt Arp
    [3, 12, 48, 26, -98, 2], // Sapphire Antenna
    [8, 12, 58, 35, -96, 0], // Orbit Hammer
    [9, 0, 61, 55, -72, 3], // Horizon Plectrum
    [6, 12, 57, 61, -84, 2], // Laser Point
    [4, 19, 34, 23, -63, 0], // Cherry Spring
    [3, 0, 56, 27, -52, 1], // Mirror Drizzle
    [8, 12, 58, 12, -92, 1], // Rust Harpsichord
    [6, 0, 65, 73, -95, 1], // Cliff Pebbles
    [10, 12, 51, 13, -82, 0], // Alien Mandolin
    [8, 0, 79, 56, -96, 2], // Stone Pipa
    [9, 12, 46, 41, -83, 1], // Hologram Peg
    [11, 12, 42, 53, -95, 1], // Cut Ice
    [4, 12, 53, 66, -87, 1], // Crown Dulcimer
    [2, 0, 69, 14, -76, 4], // Rubber Splice
    [7, 12, 66, 60, 84, 0], // Cathedral Halo
    [5, 0, 63, 91, 66, 0], // Endless Fjord
    [2, 0, 52, 32, 62, 0], // Obsidian Choir
    [0, 0, 67, 74, 64, 0], // Brass Horizon
    [6, 12, 47, 57, -71, 0], // Verdigris Film
    [4, 12, 54, 64, 71, 0], // Moonstone Choirglass
    [1, 0, 67, 39, 56, 0], // Ember Aurora
    [8, 12, 44, 17, 64, 0], // Midsummer Hush
    [10, 12, 51, 29, 92, 0], // Astral Canopy
    [11, 19, 31, 35, -62, 0], // Crystalline Dunes
    [7, 0, 52, 49, 78, 0], // Opaline Vesper
    [3, 0, 49, 37, 48, 0], // Tarnished Cinema
    [5, 12, 53, 68, 89, 0], // Breathing Velvet
    [6, 12, 43, 67, 37, 0], // Dawn Static
    [0, 12, 55, 58, 74, 0], // Heat Mirage Strings
    [4, 19, 34, 28, -82, 0], // Antarctic Bellfield
    [8, 0, 56, 61, 92, 0], // The Slow Crossing
    [9, 12, 43, 56, 63, 0], // Violet Causeway
    [1, 0, 57, 74, 83, 0], // Copper Cloudbank
    [10, 0, 52, 35, 58, 0], // Tidal Cord
    [4, 12, 46, 62, -43, 0], // Lantern Over Snow
    [5, 19, 52, 77, 83, 0], // Cerulean Tapestry
    [7, 0, 59, 18, 38, 0], // Hollow Cathedral
    [0, 0, 60, 64, 66, 0], // Citadel at Rest
    [6, 0, 77, 64, 39, 0], // Orbit Clock
    [4, 12, 43, 75, 24, 0], // Glass Chain Drive
    [8, 0, 63, 45, 11, 0], // Ritual Step
    [7, 12, 41, 62, -44, 0], // Waltz of Sparks
    [9, 0, 65, 72, 21, 1], // Serrated Sequencer
    [0, 0, 68, 47, 41, 0], // Processional Wave
    [5, 12, 53, 90, 61, 0], // Aurora Gate
    [1, 0, 74, 44, 21, 2], // Quake Sequence
    [3, 12, 44, 38, -31, 1], // Switchyard
    [2, 0, 61, 34, 42, 0], // Magnet Tides
    [10, 0, 63, 45, 28, 0], // Prismatic Clockwork
    [7, 0, 53, 69, 62, 0], // Propulsion Choir
    [11, 0, 47, 17, 77, 0], // Silica Scan
    [6, 12, 43, 45, 52, 0], // Shiver Motor
    [4, 0, 63, 67, 44, 0], // Ceremony of Glass
    [1, 0, 76, 29, 52, 1], // Carbon Tremor
    [9, 0, 72, 47, 22, 0], // Night Bus Pulse
    [5, 0, 65, 84, 32, 0], // Blue Relay
    [10, 12, 48, 22, 21, 0], // Gyroscope
    [7, 12, 45, 46, 54, 0], // Chorus Engine
    [0, 0, 65, 75, 24, 2], // Burner Matrix
    [4, 12, 47, 44, 36, 0], // Winter Telegraph
    [2, 0, 52, 23, 66, 0], // Deep Radar
    [6, 0, 73, 42, 27, 0], // Helix March
    [11, 19, 43, 63, 72, 0], // Ice Under Radio
    [2, -12, 57, 12, 82, 0], // Sunken Transmitter
    [2, 0, 74, 36, 28, 0], // Vocal Fossil
    [5, 12, 68, 86, 88, 0], // Blind Observatory
    [3, 0, 52, 77, -57, 0], // Ash Under Ice
    [4, 19, 38, 72, -44, 0], // Prismatic Rain
    [6, 12, 54, 17, 35, 0], // Signal in the Dunes
    [1, -12, 72, 73, 55, 0], // Eclipse Murmur
    [10, 12, 56, 64, 53, 0], // Scattered Prism
    [2, 0, 55, 11, 62, -2], // Whale Receiver
    [7, 0, 71, 14, 84, 0], // An Empty Station
    [9, 12, 43, 33, 77, 0], // Lunar Grating
    [11, 12, 53, 15, -48, 0], // Cinder Dust
    [6, 0, 65, 88, 67, 0], // Heavenly Circuit Break
    [4, 19, 43, 57, 34, 0], // Ghost Harmonics
    [1, -12, 58, 41, 88, 0], // Tectonic Film
    [7, 12, 64, 58, 64, 0], // Threaded Halos
    [3, 0, 59, 52, 26, 0], // Rust and Halite
    [4, 12, 51, 79, -66, 0], // Porcelain Scintilla
    [2, 0, 54, 46, 61, 0], // Granite Choir
    [10, 12, 45, 49, -55, 0], // Morning Capacitors
    [8, -12, 63, 44, 72, 0], // Kelp Forest Radio
    [6, 12, 49, 56, -63, 0], // Carbon Flurries
    [5, 12, 67, 77, 92, 0], // Light Through Fog
    [3, -12, 72, 66, -97, 16], // Iron Gate Impact
    [11, 12, 59, 72, 84, -7], // Event Horizon Riser
    [5, -12, 83, 49, -87, 22], // Concrete Kick
    [10, 0, 67, 12, 83, -5], // Tidal Sweep
    [1, 0, 83, 55, -91, 14], // Molten Latch
    [4, 19, 57, 74, -67, 12], // Ice Bell Fall
    [9, -12, 81, 22, -69, 19], // Breaker Low Hit
    [6, 12, 64, 41, -72, -5], // Stratosphere Stinger
    [11, 12, 52, 56, -94, 13], // Short Circuit Snare
    [2, 0, 74, 37, 82, 1], // Fissure Sweep
    [3, -12, 71, 54, -56, 9], // Pressure Door
    [10, 19, 59, 12, -96, -8], // Satellite Chirp
    [6, 0, 67, 55, 74, -7], // Plasma Ribbon
    [8, 12, 73, 67, -95, 17], // Kiln Pop
    [11, 12, 64, 76, 85, 0], // Solar Noise Tail
    [4, 12, 63, 35, -96, 16], // Vacuum Ping
    [2, 0, 83, 41, -44, 8], // Vox Downlifter
    [3, 12, 65, 67, -83, 12], // Magnet Flechette
    [7, 12, 61, 55, -81, 15], // Bright Atmospheric Hit
    [9, 0, 65, 43, 16, 6], // Power-Down Siren
    [4, 19, 51, 29, -36, -1], // The Last Beacon
    [1, -12, 82, 47, -83, 17], // Pressure Wave
    [11, 0, 72, 27, -87, 21], // Terminal Arc
    [5, 0, 74, 67, 84, -2], // Minute to Daybreak
];
