# FaShot

<img src="./logo.png" alt="Logo de FaShot" width="120">

**FaShot** es una aplicación de escritorio para Windows que te permite recortar una zona de la pantalla, anotarla y copiarla o guardarla como PNG. Está escrita en Rust con APIs nativas de Windows y funciona desde la bandeja del sistema.

La versión actual es **0.5.3**, para **Windows 10 x64 (1703 o posterior) y Windows 11 x64**.

[Descargar FaShot para Windows x64](https://github.com/deiber711/FaShot/releases/latest/download/fashot.exe) · [Ver versiones y notas](https://github.com/deiber711/FaShot/releases)

**El atajo de captura es personalizable.** Puedes usar una tecla como F8 o una combinación como Ctrl + Alt + K. Para cambiarlo, abre **Ajustes → Cambiar atajo** desde la bandeja y pulsa las teclas que quieras usar.

## Cómo usarlo

1. Abre `fashot.exe`. Su icono aparecerá junto al reloj, posiblemente entre los iconos ocultos.
2. Pulsa tu atajo de captura (por defecto **Ctrl + Mayús + F9**) o haz clic derecho en el icono y elige **Capturar área**.
3. Arrastra sobre la imagen congelada del escritorio. Puedes mover el recorte desde el interior o cambiar su tamaño desde los bordes y las esquinas. Con **Ctrl + A** seleccionas todo el escritorio, incluidos los monitores conectados.
4. Si quieres hacer anotaciones, elige una herramienta en la barra. Luego copia la imagen al portapapeles o guárdala como PNG.

## Ajustes

Abre **Ajustes** desde el icono de la bandeja. Allí puedes activar **Iniciar con Windows** y cambiar el atajo de captura.

1. Pulsa **Cambiar atajo**.
2. Presiona la tecla elegida, por ejemplo **F8**. Para una combinación, mantén pulsados Ctrl, Mayús o Alt y pulsa la tecla principal.
3. Comprueba el resultado y pulsa **Guardar**. El cambio se aplica al instante y se guarda para tu cuenta.

**Esc** interrumpe la asignación. **Predeterminado** recupera Ctrl + Mayús + F9 al guardar. Si Windows o una aplicación reservan el nuevo atajo, FaShot conserva el anterior. Algunas teclas como Impr Pant pueden ser interceptadas antes de llegar a FaShot. F12 y las combinaciones con la tecla Windows están excluidas.

La detección solo funciona mientras el botón de asignación tiene el foco. Se guarda el código de tecla virtual de Windows y los modificadores. El atajo global se pausa mientras editas una captura.

## Herramientas de edición

| Tecla | Herramienta | Qué hace |
| --- | --- | --- |
| 1 | Selección | Mueve el recorte o cambia su tamaño. |
| 2 | Lápiz | Dibuja a mano alzada. |
| 3 | Flecha | Señala un punto del recorte. |
| 4 | Rectángulo | Dibuja un contorno. |
| 5 | Texto | Añade una línea de texto. Pulsa Enter para confirmarla. |
| 6 | Resaltar | Marca una zona con color translúcido. |
| 7 | Pixelar | Aplica un mosaico a una zona. |

La barra ofrece siete colores y tres grosores. Puedes deshacer con **Ctrl + Z**, rehacer con **Ctrl + Y** o **Ctrl + Mayús + Z** y ocultar o mostrar la barra con **Tab**. Si necesitas ocultar información sensible, déjala fuera del recorte. El pixelado puede dejar detalles reconocibles.

## Copiar, guardar o cancelar

| Atajo | Acción |
| --- | --- |
| Ctrl + C o Enter | Copia el recorte con sus anotaciones al portapapeles. Si estás escribiendo, Enter confirma primero el texto. |
| Ctrl + S | Abre **Guardar como** para elegir el nombre y la ubicación del PNG. |
| Ctrl + Mayús + S | Guarda un PNG con fecha y hora en la carpeta **FaShot** dentro de **Imágenes**. |
| Esc | Descarta la edición en curso o cierra la captura. El clic derecho cancela la captura completa. |

El portapapeles y el archivo PNG incluyen las anotaciones visibles dentro del recorte. El historial de edición se conserva durante la captura.

## Rendimiento

Mientras espera en la bandeja, FaShot responde a eventos de Windows y libera la imagen y el historial al cerrar cada captura. La imagen del escritorio se toma al iniciar una selección.

En una prueba local de la versión 0.5.1 compilada en modo release a 1080p, FaShot usó **1,27 MiB de RAM privada residente** después de abrirse y **1,72 MiB** diez segundos después de guardar un PNG de 800 × 440. Son lecturas puntuales de esa prueba.

## Compilar desde el código fuente

Necesitas Rust con la herramienta de compilación MSVC, los componentes de C++ de Visual Studio Build Tools y el Windows SDK. Desde la raíz del proyecto, ejecuta en PowerShell:

```powershell
cargo build --release
.\target\release\fashot.exe
```

Si el compilador de recursos del SDK está en una ubicación personalizada, asigna la ruta completa de `rc.exe` a la variable de entorno `RC` antes de compilar.

## Compatibilidad de captura

La selección funciona sobre el escritorio de varios monitores. La validación manual en equipos con escalas distintas sigue pendiente. El contenido protegido puede aparecer en negro y los colores pueden variar en pantallas HDR.
