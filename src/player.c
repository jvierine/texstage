// A small bridge to the installed libmpv headers. All calls are on the GL thread.
#define GL_GLEXT_PROTOTYPES
#include <GL/gl.h>
#include <EGL/egl.h>
#include <mpv/client.h>
#include <mpv/render_gl.h>
#include <stdlib.h>

typedef struct {
    mpv_handle *mpv;
    mpv_render_context *renderer;
    GLuint framebuffer;
    mpv_opengl_fbo target;
} Player;

static void *resolve(void *unused, const char *name) {
    (void)unused;
    return (void *)eglGetProcAddress(name);
}

void player_close(Player *p) {
    if (p->framebuffer) glDeleteFramebuffers(1, &p->framebuffer);
    if (p->renderer) mpv_render_context_free(p->renderer);
    if (p->mpv) mpv_terminate_destroy(p->mpv);
    free(p);
}

Player *player_open(const char *path, GLuint texture, int w, int h, const char *start, const char *end, int looping) {
    Player *p = calloc(1, sizeof *p);
    if (!p) return NULL;
    mpv_handle *m = p->mpv = mpv_create();
    if (!m) goto fail;
    mpv_set_option_string(m, "vo", "libmpv");
    mpv_set_option_string(m, "hwdec", "auto");
    mpv_set_option_string(m, "keep-open", "yes");
    mpv_set_option_string(m, "audio-display", "no");
    mpv_set_option_string(m, "osc", "no");
    if (mpv_set_option_string(m,"start",start)<0) goto fail;
    if (looping && end) {
        if (mpv_set_option_string(m,"ab-loop-a",start)<0 ||
            mpv_set_option_string(m,"ab-loop-b",end)<0) goto fail;
    } else if (end && mpv_set_option_string(m,"end",end)<0) goto fail;
    if (mpv_initialize(m) < 0) goto fail;
    mpv_observe_property(m, 1, "eof-reached", MPV_FORMAT_FLAG);
    mpv_observe_property(m, 2, "time-pos", MPV_FORMAT_DOUBLE);
    mpv_opengl_init_params gl = {resolve, NULL};
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_API_TYPE, MPV_RENDER_API_TYPE_OPENGL},
        {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &gl}, {0}
    };
    if (mpv_render_context_create(&p->renderer, m, params) < 0) goto fail;
    glBindTexture(GL_TEXTURE_2D, texture);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, w,h,0,GL_RGBA,GL_UNSIGNED_BYTE,NULL);
    glBindTexture(GL_TEXTURE_2D, 0);
    glGenFramebuffers(1, &p->framebuffer);
    glBindFramebuffer(GL_FRAMEBUFFER, p->framebuffer);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, texture, 0);
    int ok = glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    if (!ok) goto fail;
    p->target = (mpv_opengl_fbo){(int)p->framebuffer,w,h,GL_RGBA8};
    const char *load[] = {"loadfile", path, NULL};
    if (mpv_command_async(m,0,load)<0) goto fail;
    return p;
fail:
    player_close(p);
    return NULL;
}

void player_pause(Player *p, int paused) {
    mpv_set_property_async(p->mpv,0,"pause",MPV_FORMAT_FLAG,&paused);
}

void player_restart(Player *p, const char *start) {
    const char *seek[] = {"seek",start,"absolute+exact",NULL};
    mpv_command_async(p->mpv,0,seek);
    player_pause(p,0);
}

int player_draw(Player *p, double *position, int *ended) {
    for (;;) {
        mpv_event *e = mpv_wait_event(p->mpv,0);
        if (e->event_id == MPV_EVENT_NONE) break;
        if (e->event_id == MPV_EVENT_PROPERTY_CHANGE) {
            mpv_event_property *prop = e->data;
            if (prop->format == MPV_FORMAT_DOUBLE && e->reply_userdata == 2)
                *position = *(double *)prop->data;
            if (prop->format == MPV_FORMAT_FLAG && e->reply_userdata == 1)
                *ended = *(int *)prop->data;
        }
        if (e->event_id == MPV_EVENT_END_FILE &&
            ((mpv_event_end_file *)e->data)->error < 0) return -1;
    }
    if (!(mpv_render_context_update(p->renderer) & MPV_RENDER_UPDATE_FRAME)) return 0;
    int block = 0;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_OPENGL_FBO, &p->target},
        {MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME, &block}, {0}
    };
    glDisable(GL_SCISSOR_TEST);
    glDisable(GL_BLEND);
    int result = mpv_render_context_render(p->renderer,params);
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    return result < 0 ? -1 : 1;
}
