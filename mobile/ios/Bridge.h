// Rusty GUI portable ABI v1. Numerical arguments are logical points.
#include <stdint.h>
void rg_init(int32_t dark, int32_t reduced);
int32_t rg_resize(float width, float height, float scale, int32_t compact);
uint8_t *rg_buffer(int32_t length);
int32_t rg_event(int32_t kind, float x, float y, float a, float b, int32_t modifiers);
int32_t rg_frame(void);
int32_t rg_size(void);
const uint8_t *rg_data(void);
int32_t rg_access_size(void);
const uint8_t *rg_access(void);
int32_t rg_clip_size(void);
const uint8_t *rg_clip(void);
void rg_destroy(void);
float rg_caret(int32_t axis);
const uint8_t *rg_texture(uint32_t id);
uint32_t rg_access_revision(void);
uint32_t rg_editor_id(void);
int32_t rg_texture_size(uint32_t id);
