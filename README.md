# AppAccessLocker (AAL)

Wrapper nativo para **Fedora 45 / GNOME (Wayland)** que exige una clave (PIN
numérico o contraseña) antes de abrir una aplicación y la **congela** cuando
dejas de usarla, volviendo a pedir autenticación para reanudarla. Tiene dos
modos de bloqueo, que se pueden cambiar **en vivo**, y un interruptor global:

| Modo | Qué vigila | Cuándo bloquea | Cómo desbloquea |
|---|---|---|---|
| **Clásico** (por defecto) | Inactividad de teclado/ratón (`org.gnome.Mutter.IdleMonitor`) | 30 s sin actividad | Clave |
| **Autenticador** | La **cámara**: ¿está el usuario registrado frente al equipo? | 3 s sin reconocerte (comprueba cada 1 s) | **Automático** al reconocerte de frente; la clave solo se habilita si la cámara reconoce tu rostro |

Cómo funciona: en lugar de lanzar la app directamente, se lanza a través del
binario `app-access-locker`, que muestra una ventana de login. Si la clave es
correcta, arranca la app real y un **supervisor** mantiene el monitor del modo
activo, releyendo la configuración cada pocos segundos (ver
[sección 4](#interruptor-global-y-cambios-en-vivo)). Al bloquear, envía
`SIGSTOP` al proceso y muestra un lockscreen a pantalla completa; al
autenticar envía `SIGCONT` y reanuda.

```
usuario → app-access-locker /ruta/app [args] → [clave] → app real
                                                  ↑ (inactividad | usuario ausente) SIGSTOP → lockscreen → SIGCONT
```

Ejecutado **sin argumentos**, abre la ventana de **configuración**, protegida
con tu clave: interruptor global, modo de bloqueo, candado de confirmación,
rostro registrado y cambio de clave.

---

## 1. Requisitos

Probado en **Fedora 45 Workstation** con sesión **GNOME sobre Wayland**. Usa el
IdleMonitor de Mutter, así que requiere GNOME.

**Compilación:**
```bash
sudo dnf install cargo rustc gtk4-devel libadwaita-devel pkgconf-pkg-config
```

**Ejecución:**
```bash
sudo dnf install gnome-keyring        # proveedor Secret Service para el crate `keyring`
```
`busctl` (systemd) y GNOME/Mutter ya vienen con la sesión de escritorio.

**Modo Autenticador (opcional):**
- Una webcam V4L2 que ofrezca MJPG (prácticamente todas las integradas). Se
  accede a `/dev/video0` directamente; no hace falta pertenecer al grupo
  `video` en Fedora (logind da acceso al usuario de la sesión).
- Los dos modelos ONNX del paquete `buffalo_sc` de insightface (≈16 MB), en
  `~/.local/share/appaccesslocker/models/`:
  ```bash
  mkdir -p ~/.local/share/appaccesslocker/models && cd $_
  curl -L -o buffalo_sc.zip https://github.com/deepinsight/insightface/releases/download/v0.7/buffalo_sc.zip
  unzip -o buffalo_sc.zip && rm buffalo_sc.zip
  ls   # det_500m.onnx  w600k_mbf.onnx
  ```
- **Gestos de mano (opcional, experimental)**: dos modelos ONNX de MediaPipe
  (≈8 MB, licencia Apache 2.0, vía opencv_zoo) en la misma carpeta:
  ```bash
  cd ~/.local/share/appaccesslocker/models
  base=https://huggingface.co/opencv
  curl -LO $base/palm_detection_mediapipe/resolve/main/palm_detection_mediapipe_2023feb.onnx
  curl -LO $base/handpose_estimation_mediapipe/resolve/main/handpose_estimation_mediapipe_2023feb.onnx
  ```
  Sin ellos, el candado usa solo gestos de cabeza.
- **Sin dependencias nativas nuevas**: la captura (V4L2) y la inferencia (ONNX)
  van en Rust puro (`linuxvideo`, `tract-onnx`). No requiere OpenCV, clang,
  libv4l ni onnxruntime.

---

## 2. Alojamiento del proyecto (clonar / exportar)

```bash
git clone https://github.com/Don-Riko/AppAccessLocker.git
cd AppAccessLocker
```

Para exportarlo a otra máquina basta con clonar el repo y recompilar — no hay
estado embebido en el binario. El PIN se guarda en el **keyring del usuario**
(Secret Service), no en el repo, así que cada equipo/usuario define el suyo en
el primer arranque.

---

## 3. Compilación y despliegue del binario

```bash
cargo build --release          # genera target/release/app-access-locker
```

Copia el binario a un directorio en el `PATH` (el `.desktop` invoca
`app-access-locker` sin ruta absoluta):

```bash
# Opción usuario (recomendada, sin sudo):
install -Dm755 target/release/app-access-locker ~/.local/bin/app-access-locker

# Opción sistema (para todos los usuarios):
sudo install -Dm755 target/release/app-access-locker /usr/local/bin/app-access-locker
```

Asegúrate de que `~/.local/bin` esté en el `PATH` (en Fedora ya lo está por
defecto para sesiones de login). Verifica:

```bash
command -v app-access-locker
```

---

## 4. Configuración inicial

En el **primer arranque**, si no hay clave configurada, se abre la ventana de
creación de clave:

```bash
app-access-locker            # sin argumentos → crear clave / ventana de configuración
```

Elige el tipo, escríbela dos veces y pulsa **Guardar clave**:

| Tipo | Reglas al crearla |
|---|---|
| **PIN numérico** (por defecto) | Solo dígitos, de 4 a 12 |
| **Contraseña** | De 8 a 128 caracteres |

Se almacena en el keyring del usuario mediante `argon2` (hash) + `keyring`
(Secret Service); el tipo se guarda en `settings.json`. Vuelve a abrir la
aplicación tras crearla.

Con la clave ya creada, `app-access-locker` sin argumentos abre la **ventana de
configuración**. **Pide la clave para entrar** (tras 5 fallos se bloquea 30 s),
así que ni el interruptor global ni el resto de ajustes se pueden tocar con el
rostro. Tiene estos bloques; **cada control guarda al instante** y lo confirma
releyendo el archivo, no hay botón «Guardar»:

1. **Protección activa**: el interruptor global.
2. **Modo de bloqueo**: Clásico (temporizador) o Autenticador (cámara). No deja
   activar el Autenticador sin rostro registrado o sin los modelos.
3. **Candado de confirmación** (solo modo Autenticador): cuándo exigir gestos
   aleatorios tras reconocerte, y si incluyen un gesto de mano. Ver
   [sección 6](#6-modo-autenticador-cámara).
4. **Rostro registrado**: registrar, volver a registrar o eliminar tu rostro.
5. **Clave de acceso**: cambiarla (pide la actual) y elegir PIN o contraseña.

### Interruptor global y cambios en vivo

- **Protección activa = apagada**: las apps se abren **sin pedir clave** y sin
  monitor, y las que estaban bloqueadas se reanudan al instante. Si se vuelve
  a encender, las apps abiertas empiezan a vigilarse de nuevo (la que se abrió
  mientras estaba apagada no vuelve a pedir la clave de entrada).
- Cada app protegida tiene un **supervisor** que relee `settings.json` cada 2 s.
  Cambiar de modo, apagar el interruptor o cambiar de cámara se aplica **a las
  apps ya abiertas**, sin reabrirlas. Un archivo ilegible o a medias se ignora
  (se conserva la última configuración válida) y el guardado es atómico.
- Si el modo Autenticador no tiene rostro o modelos, se cae al modo **Clásico**,
  nunca a «sin bloqueo»; se reevalúa cada 10 s por si lo corriges después.

> Tras **actualizar el binario**, las apps ya abiertas siguen con el wrapper
> anterior hasta que las cierres y las vuelvas a abrir.

### Registrar el rostro (modo Autenticador)

Pulsa **Registrar rostro…** y sigue las instrucciones en pantalla con buena
iluminación: 5 muestras **de frente**, 3 con la **cabeza girada** y 3 de frente
otra vez (unos 5–10 s). El giro también sirve como verificación de vida durante
el registro. Después marca **Autenticador**.

**Privacidad:** solo se guarda una *firma numérica* del rostro (vector de 512
números) en el keyring, junto a la clave. **Nunca se almacenan imágenes.** La
cámara solo se enciende en modo Autenticador, mientras una app protegida está
abierta, y el lockscreen avisa de que está activa.

---

## 5. Enrutamiento de aplicaciones a bloquear

Aquí se decide **qué apps quedan protegidas**: solo las que tengan un lanzador
envuelto por AAL. El resto del sistema no se toca.

El bloqueo se aplica **por aplicación** sustituyendo su lanzador `.desktop` por
uno que pase la app real como argumento del locker:

```
Exec=app-access-locker /ruta/real/de/la/app %U
```

Un `.desktop` en `~/.local/share/applications/` con el **mismo nombre** que uno
del sistema lo sobrescribe solo para tu usuario.

**Ejemplo — bloquear Google Chrome:**

1. Averigua el `Exec` real de la app:
   ```bash
   grep -m1 '^Exec=' /usr/share/applications/google-chrome.desktop
   # Exec=/usr/bin/google-chrome-stable %U
   ```
2. Copia el lanzador a tu carpeta de usuario:
   ```bash
   cp /usr/share/applications/google-chrome.desktop ~/.local/share/applications/
   ```
3. Edita solo la línea `Exec=` para envolverla con el locker:
   ```ini
   Exec=app-access-locker /usr/bin/google-chrome-stable %U
   ```
4. Refresca la base de datos de lanzadores:
   ```bash
   update-desktop-database ~/.local/share/applications
   ```

A partir de ahora, abrir Chrome desde el menú pedirá la clave. Repite el proceso
para cada app que quieras proteger. Para **desbloquear** una app, borra su
`.desktop` de `~/.local/share/applications/`.

**Ejemplo — bloquear Visual Studio Code:**

```bash
cp /usr/share/applications/code.desktop ~/.local/share/applications/
sed -i 's|^Exec= */usr/share/code/code %F|Exec=app-access-locker /usr/share/code/code %F|' \
    ~/.local/share/applications/code.desktop
update-desktop-database ~/.local/share/applications
```

> ⚠️ **Acciones del lanzador (`[Desktop Action …]`).** Muchos `.desktop` tienen
> entradas extra (p. ej. *New Window*, *New Incognito Window*, *New Empty
> Window*) con su **propio `Exec=`**, accesibles con clic derecho en el dock.
> Si no las envuelves también, abren la app **sin clave**. Revisa todas:
> ```bash
> grep -n '^Exec=' ~/.local/share/applications/code.desktop
> ```
> y envuelve cada una, por ejemplo:
> ```ini
> Exec=app-access-locker /usr/share/code/code --new-window %F
> ```
> Al reemplazar el binario de `app-access-locker` no hay que tocar los
> `.desktop`: siguen apuntando a la misma ruta.

### Lanzador del propio AppAccessLocker (modo gestión)

El directorio `data/` incluye el lanzador y el icono. Sus nombres deben coincidir
con el *application id* (`com.tudominio.AppAccessLocker`) para que GNOME
muestre el icono correcto en la barra de tareas bajo Wayland:

```bash
install -Dm644 data/com.tudominio.AppAccessLocker.svg \
  ~/.local/share/icons/hicolor/scalable/apps/com.tudominio.AppAccessLocker.svg
install -Dm644 data/com.tudominio.AppAccessLocker.desktop \
  ~/.local/share/applications/com.tudominio.AppAccessLocker.desktop
gtk-update-icon-cache -f -t ~/.local/share/icons/hicolor
update-desktop-database ~/.local/share/applications
```

El `Exec=` de ese `.desktop` contiene la ruta `/home/ricardoaguilar/.local/bin/...`;
cámbiala por la de tu usuario. Si el icono sigue genérico, cierra sesión y
vuelve a entrar.

---

## 6. Modo Autenticador (cámara)

Con una app protegida abierta, un hilo en segundo plano toma un fotograma cada
**1 s**, detecta el rostro (SCRFD-500m), lo alinea y calcula su firma
(MobileFaceNet, 512-d), y la compara con la registrada (similitud coseno,
umbral 0.40). Si pasan **3 s** sin reconocerte (o la cámara falla), la app se
congela y aparece el lockscreen.

**Desbloqueo automático**, en dos pasos:

1. **Identidad frontal**: debes verte de frente y ser reconocido en 3 lecturas
   seguidas (el muestreo sube a 2/s mientras está bloqueada).
2. **Candado de confirmación** (según política): instrucciones **aleatorias**
   en pantalla que una foto o un vídeo grabado no pueden acatar a tiempo.
   - *Gesto de cabeza* (siempre): *Gira la cabeza hacia TU IZQUIERDA / TU
     DERECHA*, *Inclina la cabeza hacia un hombro* o *Acércate a la cámara*.
     Tienes 12 s; después debes volver a la posición neutra.
   - *Gesto de mano* (opcional, ver abajo): **antes** del de cabeza, muestra con
     la mano *palma abierta*, *puño*, *solo el índice*, *dos dedos* (índice y
     corazón) o *tres dedos* (índice, corazón y anular). Debe mantenerse en 2
     lecturas seguidas y con tu rostro reconocido en el mismo fotograma.

   Tras 3 instrucciones fallidas en un paso se remite a la clave.

| Política (`liveness_policy`) | Cuándo pide el gesto |
|---|---|
| `always` | Siempre |
| `uncertain` (por defecto) | Si la similitud media < `face_strong_threshold` (0.60), o al azar 1 de cada 4 |
| `never` | Nunca: basta reconocerte de frente |

Mientras sigas frente a la cámara, la app permanece abierta. La **clave** es
un respaldo, pero **solo se habilita mientras la cámara reconoce el rostro
registrado**: la caja de clave y el botón permanecen desactivados en caso
contrario, y el clic vuelve a comprobarlo (con 3 s de tolerancia desde el
último reconocimiento). Un rostro ajeno, o la ausencia de rostro, **no pueden
saltarse la barrera facial con la clave**. Con la cámara tapada, sin luz o
averiada no se puede desbloquear la app bloqueada; en ese caso cambia a modo
Clásico o apaga la protección desde la ventana de configuración (que pide la
clave, **no** el rostro), o cierra la app protegida desde otra terminal
(`pkill`).

### Gestos de mano (experimental)

Opción **«Incluir un gesto de mano y dedos»** de la ventana de configuración
(`hand_gestures`), **desactivada por defecto**. Usa el detector de palma y los
21 puntos de la mano de MediaPipe sobre `tract-onnx`, y solo se ejecuta
mientras el paso activo del candado es un gesto de mano. Un dedo largo cuenta
como extendido si la distancia de su punta a la muñeca supera en más de 1,25
veces la de su articulación media (PIP). **El pulgar no se evalúa** (con una
sola cámara su estado es ambiguo).

> ⚠️ **Sin calibrar.** El umbral de 1,25 solo se ha comprobado sobre una foto de
> un puño (clasificada bien); falta validarlo con mano real y con distintas
> luces. Actívala y pruébala antes de depender de ella: si los gestos no se
> reconocen, el candado remite a la clave tras 3 intentos por paso.

### Uso de la cámara por otras apps

Mientras AAL vigila, tiene la cámara abierta, así que otra app (Zoom, Meet,
Cheese…) no podría usarla. AAL detecta el intento (inotify sobre
`/dev/video0` + recorrido de `/proc/*/fd`) y pregunta:

> Se detectó otro intento de uso de la cámara por parte de **{App}**.

- **SÍ**: solo se acepta si en ese momento te reconoce la cámara. AAL libera la
  cámara, suspende el Locker y muestra un aviso permanente
  («Locker desactivado temporalmente»). La app que pidió la cámara ya habrá
  fallado contra AAL, así que **ciérrala y ábrela de nuevo** (en Zoom basta
  pulsar el botón de vídeo). AAL espera hasta 90 s a que empiece a transmitir y,
  **cuando deja de transmitir**, recupera la cámara y restaura el Locker.
- **NO** (o cerrar el diálogo): se mantiene el Locker y la otra app no accede
  a la cámara. No se vuelve a preguntar por ese mismo proceso mientras siga
  abierto. El diálogo permanece hasta que lo respondas, aunque la otra app
  ya se haya rendido.
- Con la app protegida **bloqueada** no se pregunta: la cámara sigue ocupada y
  se desbloquea con el rostro.

Se detectan tanto las apps que abren `/dev/video0` directamente como las que usan
el portal de cámara de PipeWire (vía `pw-dump`). La primera vez, la otra app
siempre falla: AAL no puede preguntar antes de que ella lo intente. Mientras
dura la suspensión la app protegida queda **sin protección** por diseño.

### Ajustes (`~/.config/appaccesslocker/settings.json`)

```json
{
  "enabled": true,                       // interruptor global (apagado: sin clave ni vigilancia)
  "credential_kind": "pin",              // "pin" | "password": solo afecta a las reglas al crearla y a los textos
  "lock_mode": "authenticator",          // "classic" | "authenticator"
  "camera_device": "/dev/video0",
  "presence_check_interval_secs": 1,     // cada cuánto se comprueba la presencia
  "presence_lock_after_secs": 3,         // segundos sin reconocerte antes de bloquear
  "face_match_threshold": 0.4,           // similitud mínima para "eres tú"
  "face_strong_threshold": 0.6,          // similitud a partir de la cual no se pide gesto (uncertain)
  "liveness_policy": "uncertain",        // "always" | "uncertain" | "never"
  "hand_gestures": false                 // añadir un gesto de mano al candado (experimental)
}
```

El interruptor, el modo, la política, los gestos de mano y la clave se cambian
desde la ventana de configuración; el resto, editando el archivo. Los cambios
se aplican **en vivo** a las apps ya abiertas en unos 2 s.

### Ajuste del bloqueo por inactividad (modo Clásico)

El umbral está en `src/monitor/activity.rs`:

```rust
pub const IDLE_LIMIT_MS: u64 = 30_000;   // 30 s
```

Cámbialo y recompila para endurecer o relajar el tiempo de inactividad.

---

## 7. Replicar en otra máquina (checklist)

```bash
git clone https://github.com/Don-Riko/AppAccessLocker.git && cd AppAccessLocker
sudo dnf install cargo rustc gtk4-devel libadwaita-devel gnome-keyring
cargo build --release
install -Dm755 target/release/app-access-locker ~/.local/bin/app-access-locker
app-access-locker                      # crea la clave inicial (PIN o contraseña)
# lanzador + icono de AAL y un .desktop wrapper por cada app a proteger (sección 5)

# Opcional, modo Autenticador:
mkdir -p ~/.local/share/appaccesslocker/models && cd $_
curl -L -o buffalo_sc.zip https://github.com/deepinsight/insightface/releases/download/v0.7/buffalo_sc.zip
unzip -o buffalo_sc.zip && rm buffalo_sc.zip && cd -
app-access-locker                      # Registrar rostro… → Autenticador (guarda al instante)

# Opcional, gestos de mano (experimental): modelos de la sección 1
```

El rostro se registra **por máquina y usuario** (vive en su keyring), igual que
la clave.

---

## Limitaciones conocidas

- **Solo GNOME**: el monitor de inactividad depende de
  `org.gnome.Mutter.IdleMonitor`; en KDE/otros no detectará inactividad.
- El bloqueo evita el lanzamiento por el menú, no impide ejecutar el binario
  real directamente desde una terminal. Revisa también las `[Desktop Action]`
  de cada lanzador (sección 5).
- **Autenticador / anti-suplantación**: el candado de confirmación detiene
  fotografías y vídeos grabados, pero no a alguien que reproduzca un vídeo
  *interactivo* (p. ej. una videollamada en directo del usuario). El detector
  da solo 5 puntos (ojos, nariz, comisuras): no se pueden exigir parpadeos,
  guiños ni gestos de boca; haría falta un modelo de landmarks adicional.
- **Autenticador / condiciones**: con poca luz, contraluz fuerte o la cámara
  tapada el usuario no se reconoce y la app se bloquea (fail-closed). Como la
  clave exige también reconocer el rostro en el lockscreen, no hay desbloqueo
  hasta que la cámara vuelva a verte (la ventana de configuración sí admite la
  clave sola, para cambiar de modo).
- **Dos apps protegidas a la vez en modo Autenticador**: la cámara solo admite
  un proceso, y AAL ignora a propósito a otras instancias de sí mismo. La
  primera que abre la cámara la conserva; la segunda recibe «dispositivo
  ocupado», se bloquea y, al exigir reconocer el rostro, no puede desbloquearse.
  Mientras esto no se resuelva, usa el modo Clásico si proteges varias apps a la
  vez.
- **El interruptor protege la interfaz, no el archivo**: `settings.json` es de
  tu usuario, así que quien ya tenga una terminal en tu sesión puede editarlo o
  terminar los procesos `app-access-locker`. AAL frena a quien tiene el teclado,
  no a código que corre como tú.
- La verificación corre en CPU (~15 ms detección + ~35 ms firma por lectura);
  en modo bloqueado, a 2 lecturas/s, es un consumo pequeño pero continuo.

---

## Hoja de ruta

- **Versión para Windows (en estudio):** esta app depende de piezas propias de
  Linux (señales `SIGSTOP`/`SIGCONT`, Mutter IdleMonitor, Secret Service,
  V4L2 y lanzadores `.desktop`). Un port a Windows requeriría reemplazarlas y
  probablemente se desarrollaría como una aplicación distinta, no como una
  rama de esta. Por ahora el soporte es solo Fedora 45 / GNOME.
