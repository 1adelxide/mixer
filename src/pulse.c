#include <glib.h>
#include <math.h>
#include <pulse/glib-mainloop.h>
#include <pulse/pulseaudio.h>

// All callbacks and commands run on the GTK main context.
extern void node(int kind, unsigned id, const char *name, const char *title,
                 const char *icon, unsigned target, const char *monitor,
                 unsigned volume, int mute);
extern void defaults(const char *, const char *);
extern void failure(const char *);
extern void peak(int, unsigned, float);
static pa_context *ctx;
static pa_glib_mainloop *loop;
static guint pending, retry;
static void done(pa_context *c, int ok, void *u) {
  if (!ok)
    failure(pa_strerror(pa_context_errno(c)));
}
static void op(pa_operation *o) {
  if (o)
    pa_operation_unref(o);
  else
    failure(pa_strerror(pa_context_errno(ctx)));
}
static void sink(pa_context *c, const pa_sink_info *i, int e, void *u) {
  if (i)
    node(0, i->index, i->name, i->description, NULL, 0, i->monitor_source_name,
         pa_cvolume_max(&i->volume), i->mute);
}
static void source(pa_context *c, const pa_source_info *i, int e, void *u) {
  if (i && i->monitor_of_sink == PA_INVALID_INDEX)
    node(1, i->index, i->name, i->description, NULL, 0, i->name,
         pa_cvolume_max(&i->volume), i->mute);
}
static void input(pa_context *c, const pa_sink_input_info *i, int e, void *u) {
  if (!i)
    return;
  const char *t = pa_proplist_gets(i->proplist, PA_PROP_APPLICATION_NAME);
  node(2, i->index,
       pa_proplist_gets(i->proplist, PA_PROP_APPLICATION_PROCESS_BINARY),
       t ? t : i->name,
       pa_proplist_gets(i->proplist, PA_PROP_APPLICATION_ICON_NAME), i->sink,
       NULL, pa_cvolume_max(&i->volume), i->mute);
}
static void server(pa_context *c, const pa_server_info *i, void *u) {
  if (i)
    defaults(i->default_sink_name, i->default_source_name);
}
static gboolean refresh(void *u) {
  pending = 0;
  op(pa_context_get_sink_info_list(ctx, sink, NULL));
  op(pa_context_get_source_info_list(ctx, source, NULL));
  op(pa_context_get_sink_input_info_list(ctx, input, NULL));
  op(pa_context_get_server_info(ctx, server, NULL));
  return G_SOURCE_REMOVE;
}
static void event(pa_context *c, pa_subscription_event_type_t t, uint32_t id,
                  void *u) {
  if (!pending)
    pending = g_timeout_add(22, refresh, NULL);
}
static gboolean connect_audio(void *u);
static void state(pa_context *c, void *u) {
  switch (pa_context_get_state(c)) {
  case PA_CONTEXT_READY:
    pa_context_set_subscribe_callback(c, event, NULL);
    op(pa_context_subscribe(
        c,
        PA_SUBSCRIPTION_MASK_SINK | PA_SUBSCRIPTION_MASK_SOURCE |
            PA_SUBSCRIPTION_MASK_SINK_INPUT | PA_SUBSCRIPTION_MASK_SERVER,
        done, NULL));
    refresh(NULL);
    break;
  case PA_CONTEXT_TERMINATED:
  case PA_CONTEXT_FAILED:
    if (pending) {
      g_source_remove(pending);
      pending = 0;
    }
    defaults(NULL, NULL);
    failure("pipewire-disconnected");
    if (!retry)
      retry = g_timeout_add_seconds(3, connect_audio, NULL);
    break;
  default:
    break;
  }
}
static gboolean connect_audio(void *u) {
  retry = 0;
  if (ctx) {
    pa_context_set_state_callback(ctx, NULL, NULL);
    pa_context_disconnect(ctx);
    pa_context_unref(ctx);
  }
  ctx = pa_context_new(pa_glib_mainloop_get_api(loop), "mixer");
  pa_context_set_state_callback(ctx, state, NULL);
  pa_context_connect(ctx, NULL, PA_CONTEXT_NOAUTOSPAWN, NULL);
  return G_SOURCE_REMOVE;
}
void start_audio(void) {
  loop = pa_glib_mainloop_new(NULL);
  connect_audio(NULL);
}
static int ready(void) {
  return ctx && pa_context_get_state(ctx) == PA_CONTEXT_READY;
}
#define SETVOL(type)                                                           \
  static void vol_##type(pa_context *c, const pa_##type##_info *i, int e,      \
                         void *u) {                                            \
    if (i) {                                                                   \
      pa_cvolume v = i->volume;                                                \
      pa_cvolume_scale(&v, GPOINTER_TO_UINT(u));                               \
      op(pa_context_set_##type##_volume_by_index(c, i->index, &v, done,        \
                                                 NULL));                       \
    }                                                                          \
  }
#define pa_context_set_sink_input_volume_by_index                              \
  pa_context_set_sink_input_volume
SETVOL(sink)
SETVOL(source)
SETVOL(sink_input)
void change(int k, unsigned id, int action, unsigned value, const char *name) {
  if (!ready())
    return;
  void *u = GUINT_TO_POINTER(value);
  if (action == 0) {
    if (k == 0)
      op(pa_context_get_sink_info_by_index(ctx, id, vol_sink, u));
    if (k == 1)
      op(pa_context_get_source_info_by_index(ctx, id, vol_source, u));
    if (k == 2)
      op(pa_context_get_sink_input_info(ctx, id, vol_sink_input, u));
  } else if (action == 1) {
    if (k == 0)
      op(pa_context_set_sink_mute_by_index(ctx, id, value, done, NULL));
    if (k == 1)
      op(pa_context_set_source_mute_by_index(ctx, id, value, done, NULL));
    if (k == 2)
      op(pa_context_set_sink_input_mute(ctx, id, value, done, NULL));
  } else {
    if (k == 0)
      op(pa_context_set_default_sink(ctx, name, done, NULL));
    if (k == 1)
      op(pa_context_set_default_source(ctx, name, done, NULL));
    if (k == 2)
      op(pa_context_move_sink_input_by_index(ctx, id, value, done, NULL));
  }
}
typedef struct {
  pa_stream *s;
  int k;
  unsigned id;
} Meter;
static void read_peak(pa_stream *s, size_t n, void *u) {
  Meter *m = u;
  const void *p;
  if (pa_stream_peek(s, &p, &n) < 0 || !n)
    return;
  float v = 0;
  if (p)
    for (size_t j = 0; j < n / sizeof(float); j++)
      v = fmaxf(v, fabsf(((float *)p)[j]));
  pa_stream_drop(s);
  peak(m->k, m->id, v);
}
void unwatch(Meter *m) {
  if (!m)
    return;
  pa_stream_set_read_callback(m->s, NULL, NULL);
  pa_stream_disconnect(m->s);
  pa_stream_unref(m->s);
  g_free(m);
}
Meter *watch(int k, unsigned id, const char *dev) {
  if (!ready())
    return NULL;
  pa_sample_spec spec = {PA_SAMPLE_FLOAT32NE, 25, 1};
  pa_buffer_attr attr = {UINT32_MAX, UINT32_MAX, UINT32_MAX, UINT32_MAX,
                         sizeof(float)};
  pa_stream *s = pa_stream_new(ctx, "mixer peak", &spec, NULL);
  if (!s)
    return NULL;
  Meter *m = g_new0(Meter, 1);
  m->s = s;
  m->k = k;
  m->id = id;
  pa_stream_set_read_callback(s, read_peak, m);
  if ((k == 2 && pa_stream_set_monitor_stream(s, id) < 0) ||
      pa_stream_connect_record(s, dev, &attr,
                               PA_STREAM_PEAK_DETECT | PA_STREAM_DONT_MOVE |
                                   PA_STREAM_ADJUST_LATENCY) < 0) {
    unwatch(m);
    return NULL;
  }
  return m;
}
