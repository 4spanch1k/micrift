// C interface of the Rust engine. Must stay in step with src/ffi.rs.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct MicriftEngine MicriftEngine;

typedef struct {
    uint32_t window;
    uint32_t interval;
    float pitch;
    float formant;
    bool voice;
    bool denoise;
    bool muted;
} MicriftParams;

// state: 0 stopped, 1 starting, 2 running, 3 failed (retrying).
typedef struct {
    uint8_t state;
    uint64_t dropped;
    uint64_t missing;
    uint32_t latency_frames;
} MicriftStatus;

MicriftEngine *micrift_engine_new(void);
void micrift_engine_free(MicriftEngine *engine);
// ai_folder is null for the built-in effects. headphones plays into the default output instead of BlackHole.
void micrift_engine_start(MicriftEngine *engine, const char *device, const char *ai_folder, bool headphones);
void micrift_engine_stop(MicriftEngine *engine);
void micrift_engine_set(const MicriftEngine *engine, const MicriftParams *params);
void micrift_engine_status(const MicriftEngine *engine, MicriftStatus *status);
size_t micrift_engine_waveform(const MicriftEngine *engine, float *input, float *output, size_t count);
void micrift_engine_error(const MicriftEngine *engine, char *buffer, size_t length);
void micrift_input_devices(char *buffer, size_t length);
bool micrift_has_blackhole(void);
