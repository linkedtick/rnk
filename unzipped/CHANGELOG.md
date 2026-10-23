# Abysm — Cambios

## Rendimiento (comparado con KiwiMods)
- Mundo: el parseo de chunks y subchunks sale del hilo de red a un hilo propio (Kiwi usa corrutinas): se mantiene el
  orden de llegada, cada seccion se publica completa, cola con tope y descarte de tareas de un mundo anterior.
- `Level.onPacketBound` ya no recorre todas las entidades por cada paquete: busca por id solo en los 6 tipos de
  paquete que las entidades procesan (antes tambien PlayerAuthInput, chunks, inventario...).
- Auto Totem (ambos modulos): reaccion inmediata a totem gastado / cambio de offhand o inventario; retardo por
  defecto 100 -> 0 ms.
- Interfaz: el boton flotante lee su animacion al dibujar (sin recomponer cada fotograma); mira y coordenadas solo
  animan si el color es arcoiris/pulso (y ahora con `remember`); watermark y lista de modulos a ~30 fps; la lista
  solo anima en los modos de color que usan el offset.
- Build `release` sin depuracion y sin R8 (como Kiwi): compilar con `assembleRelease`.

## Crystal Aura y Anchor Helper piden los datos que les faltan
- Crystal Aura descartaba en silencio los soportes (y las 2 celdas de aire encima) desconocidos; ahora los pide
  al servidor como hace KiwiCrystalModule. Anchor Helper tambien pide las celdas desconocidas de su escaneo.
- `requestBlockData` limita por subchunk (350 ms) en vez de por celda: un escaneo grande ya no genera cientos
  de peticiones al servidor.

## Mundo incompleto: peticion de subchunks como KiwiMods + modulo Surround
- `KiwiWorld.requestBlockData` estaba vacio. Ahora, como en Kiwi, pide al servidor la subchunk que falta
  (`SubChunkRequestPacket`, como mucho una vez cada 350 ms por celda) y, si menos de la mitad de las secciones
  tiene datos, pide las subchunks alrededor del jugador (hasta 5 intentos por chunk, max. 512 subchunks).
- Las subchunks `SUCCESS_ALL_AIR` y las secciones sin capas pasan a ser aire conocido con el runtime id de aire
  real (con IDs hasheados el aire no es 0).
- Se sigue la distancia de vista (`ChunkRadiusUpdatedPacket`).
- Nuevo modulo **Surround** (Combat), portado de KiwiMods: anillo de obsidiana, anti-anclas, techo, boton,
  crystal check, modos de cambio MANUAL/SILENT/PACKET. Con apoyo asumido cuando el suelo aun no se conoce.
- Incluye los arreglos anteriores: parser de chunks, mapa de bloques por hash, diagnostico en el chat, y las
  correcciones de compilacion de ModuleContent/HomePage/MainScreen.

## Mapa de bloques como KiwiMods (IDs hasheados)
- `GameSession` usaba siempre el mapa secuencial estatico. Los servidores modernos mandan `blockNetworkIdsHashed`
  (runtime id = hash FNV-1a del estado), asi que el aire y los bloques reales no coincidian con el mapa y los
  modulos de combate veian un mundo irreal. Ahora se elige como Kiwi: paleta del servidor -> mapa por hash
  (`BlockMapping.toHashed()`, el hash reproduce el id de aire real -604749536) -> estatico.
- Con hashes la mitad de los IDs son negativos: `rid <= 0` / `rid > 0` pasan a `rid == 0` / `rid != 0`
  (KiwiWorld, AnchorAura, AnchorHelper).
- Logcat (`GameSession`): "Mapa de bloques: ..." y "Aire = runtime id ..." indican que ruta se uso.

## Causa raíz de los bloqueos con módulos de combate (parser de chunks)
- `ChunkSection.read` leía el índice Y de la subchunk como número de capas (orden invertido) y
  `BlockStorage` leía un `wordCount` que no existe en el formato de red. Resultado: casi todo el chunk
  quedaba desalineado y el mundo que veían Crystal/Bed/Anchor Aura era erróneo (aire/desconocido), así que
  los módulos creían tener colocaciones válidas en todas partes y actuaban (rotación, slot, paquetes) en cada tick.
- Corregido igual que KiwiMods: capas -> índice Y, palabras calculadas por bits (sin prefijo), paleta de 0 bits
  con una sola entrada, tamaño de paleta validado. Un fallo deja la subchunk como "desconocida" en vez de aire.
- `BlockStorage.getBlock` ya no lanza una excepción por lectura si el índice queda fuera de la paleta.
- Comprobado con un modelo del parser contra terreno sintético (formato de red v9): antes 0/7200 subchunks
  correctas, ahora 7200/7200 (igual que el parser de Kiwi). NO se ha probado en dispositivo.

## Diagnóstico de bloqueos (módulos de combate / Testfly)
- Nuevo `ModuleGuard` en el despacho de módulos (`GameSession`): mide cada módulo habilitado por paquete,
  avisa en el chat del juego y en logcat (etiqueta `ModuleGuard`) si tarda más de 15 ms, pausa 300 ms los
  ticks de un módulo que se pasa 3 veces seguidas y vuelca el stack del hilo de red si una fase pasa de 500 ms
  (bucle infinito / bloqueo). Todo se copia a `Android/data/com.retrivedmods.wclient/files/abysm-guard.log`.
- Las excepciones de módulos se registran con stack completo la primera vez y se resumen después (antes
  cada repetición imprimía un stack en logcat desde el hilo de red).
- `KiwiWorld.occludes` ya no crea un `Vector3i` por voxel (−28 % a −58 % de basura y ×1,6 a ×1,9 de velocidad
  en Crystal/Bed Aura; resultados idénticos bit a bit).
- `WRelay.stop()` ahora cierra el `NioEventLoopGroup` del servidor local (antes cada arranque dejaba hilos vivos).

## Módulos nuevos (portados de KiwiMods)
- Combat: Anchor Aura, Anchor Helper, Crystal Aura, Bed Aura, Pop Counter, Kiwi Auto Totem, Kiwi Killaura
- Motion: Testfly, No Slow Down
- Misc: Timer

## Módulos eliminados
- WAura, Auto HVH, AutoFight, Killaura (WClient), Crystal Smash (WClient)

## Rotaciones (Kiwi Killaura)
- Selector de modos visible: None, Snap, Normal, Silent, Body, Ping Predict, Lead Shot, Smooth, Legit, Jitter, Strafe, Anticipate, Predictive y los modos Lynx
- Nueva opción Randomize; el modo por defecto ahora es Snap

## Rendimiento y estabilidad
- Un error en un módulo ya no corta la conexión (antes: "conexión perdida / tiempo de espera agotado")
- Crystal Aura optimizado: escaneo limitado en frecuencia y tiempo, y cálculo de daño solo al jugador y a los objetivos
- Ventana overlay sin alpha de ventana y con los flags de KiwiMods (menos lag en la GUI)

## Configuración
- Los valores de tipo lista (Mode, Speed, Rot Mode) ahora son selectores en la GUI
- Autoguardado 500 ms después de cualquier cambio (módulos, valores y atajos)
- Carga robusta: un módulo con error no impide cargar los demás; se aplica en el hilo principal
- Escritura atómica del archivo de config y protección contra sobrescribir con valores por defecto

## Protocolo / mundo
- Mundo de bloques (KiwiWorld) y BlockPlacer para los módulos portados
- Mapa de bloques del protocolo 844 (1.21.114)
- heldItemSlot ahora es público en PlayerInventory

## Apariencia
- Tema en blanco y negro (GUI, atajos, minimapa y KeyStrokes)
- Pop Counter muestra [Abysm] en lugar de [Lumina]
