#pragma once
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SixMRemotePlayer {
    uint32_t player_id;
    float x, y, z, heading;
    float vx, vy, vz;
    uint16_t health;
    uint16_t flags;
    uint64_t model_hash;
    uint64_t veh_model_hash;
    char name[32];
} SixMRemotePlayer;

typedef struct SixMChatEvent {
    uint32_t sender_id;
    char sender_name[32];
    char text[240];
} SixMChatEvent;

/* Inicializa o runtime lendo sixm-session.json (retorna 0 em sucesso) */
int32_t sixm_init(const char* session_json_path);
int32_t sixm_init_with_integrity(const char* session_json_path, const char* proxy_sha256, uint32_t module_flags);
void    sixm_shutdown(void);

int32_t  sixm_is_connected(void);
int32_t  sixm_get_kick_reason(uint16_t* out_code, char* out_buf, uint32_t buf_len);
uint32_t sixm_get_local_player_id(void);
uint32_t sixm_get_rtt_ms(void);

/* Atualiza a posicao/estado do jogador local (chamado a cada frame ou tick) */
void sixm_set_local_state(
    float x, float y, float z, float heading,
    float vx, float vy, float vz,
    uint16_t health, uint16_t flags
);
void sixm_set_local_state_ex(
    float x, float y, float z, float heading,
    float vx, float vy, float vz,
    uint16_t health, uint16_t flags,
    uint64_t model_hash, uint64_t veh_model_hash
);

/* Preenche out_buf com os jogadores remotos interpolados; retorna quantidade */
uint32_t sixm_get_remote_players(SixMRemotePlayer* out_buf, uint32_t max_count);

/* Chat */
int32_t sixm_send_chat(const char* text);
int32_t sixm_poll_chat(SixMChatEvent* out_evt);

/* Relogio e clima sincronizados pelo servidor */
void sixm_get_world_state(uint8_t* hour, uint8_t* minute, uint8_t* weather);

#ifdef __cplusplus
}
#endif
