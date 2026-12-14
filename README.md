# rpgiv-rs

Intérprete local en Rust para probar un subconjunto de RPG IV con datos inventados. La biblioteca y la CLI ejecutan fuentes fijas, libres y mixtas sin conexión a IBM i. La comparación mide el comportamiento observable bajo un escenario concreto. Dos resultados iguales pueden compartir el mismo error.

## Inicio rápido

Con Rust estable y Cargo (probado con Rust 1.96.0), desde la raíz del repositorio

```sh
cargo build --release --locked
./target/release/rpgiv run examples/price.rpgle
./target/release/rpgiv diff examples/fixed.rpgle examples/mixed.rpgle
./target/release/rpgiv run examples/rows.rpgle examples/fixture.json
```

El primer programa muestra `0.3`. El segundo comando compara dos implementaciones del cálculo. El tercero lee dos artículos, solicita la tarifa para cada uno, escribe importes de `1.25` y `2.40` y registra un envío al canal `demo`.

- `rpgiv run FUENTE [escenario.json]` devuelve un informe JSON. Sale con 0 si termina bien y 2 si falla.
- `rpgiv diff IZQUIERDA DERECHA [escenario.json]` devuelve ambos informes y `equal`. Sale con 0 por igualdad, incluso ante errores de ejecución iguales, y 1 por diferencia. Los errores de uso, lectura, JSON o análisis impiden la comparación y salen con 2 por stderr.
- `effects` conserva cada pantalla, llamada externa, fila escrita y envío en orden. Importan los duplicados, espacios, valores y nombres de campos. El orden de las claves dentro de cada fila es irrelevante. `first_effect_difference` cuenta desde 1 e incluye todos los tipos de evento. Vale `null` si solo cambia el error o si todo coincide.
- `error` conserva el mensaje de ejecución y `line` identifica la línea de origen. La igualdad ignora la ubicación, las lecturas, los pasos y los campos internos no seleccionados. Una sentencia multilínea se ubica en la línea del punto y coma.

## Biblioteca

```rust
use rpgiv_rs::{Fixture, parse};

let program = parse("**free\ndcl-s n packed(5:2); n=0.1+0.2; dsply n;").unwrap();
let report = program.run_with_limit(&Fixture::default(), 100);
assert_eq!(report.error, None);
assert_eq!(report.output(), ["0.3"]);
assert_eq!(report, program.run(&Fixture::default()));
```

La dependencia local se llama `rpgiv-rs` y el módulo es `rpgiv_rs`. Se puede deserializar un `Fixture` con `serde_json::from_str`, reutilizar el programa y comparar informes con `==`. Cada ejecución crea variables, indicadores, pila, cursores y efectos propios.

## Escenarios deterministas

[Ejemplo completo](examples/fixture.json) para [el programa de artículos](examples/rows.rpgle). Todas las secciones son opcionales. Los identificadores RPG se normalizan a mayúsculas y las claves JSON se toman literalmente. Los valores de las filas son cadenas, incluidos decimales con punto e indicadores `"0"` o `"1"`.

| Clave | Comportamiento |
| --- | --- |
| `observe` | Campos globales cuyo valor final se compara además de los efectos. Por ejemplo, `["TOTAL"]`. Si falta un campo, la CLI rechaza la comparación. |
| `members` | Texto de miembros para `/COPY` e `/INCLUDE` por clave en mayúsculas, sin abrir archivos desde el fuente. En la biblioteca se usa `parse_with_members`. Se permiten 16 niveles. La línea del diagnóstico corresponde al texto expandido. |
| `dds` | Lista de textos DDS con un formato R, campos A, P o S y claves K ascendentes opcionales. Los formatos sin referencia explícita crean campos globales. Se admite tipo implícito según decimales. Los destinos de escritura siguen requiriendo `outputs`. |
| `entry` | Procedimiento local sin argumentos a invocar en un módulo `NOMAIN`. |
| `tables` | `READ stock` asigna la fila siguiente a campos declarados. Todas las filas deben tener las mismas claves. Al agotarse conserva los campos y activa `%EOF(stock)`. Sin declaración de archivo, consultar antes del primer READ da error. |
| `outputs` | Lista de campos por destino. Cada `WRITE invoice` captura sus valores actuales con ancho y escala. No modifica las tablas de entrada. |
| `calls` | Cada `CALLP rate(item)` registra argumentos por valor y asigna la misma fila de respuesta configurada para RATE. Una respuesta vacía se expresa con `{}`. |
| `context`, `date` | La extensión `%CTX('channel')` consulta una clave exacta. `%DATE()` devuelve el texto configurado sin consultar el reloj ni validar calendarios. |
| `deny` | Lista de denegaciones literales, por ejemplo `["WRITE:INVOICE","CALL:SEND","READ:STOCK"]`. Se comprueban antes del efecto y se conservan los eventos anteriores. |

`CALLP send(destino : contenido)` es un doble incorporado que registra los argumentos sin transmitir nada. Los procedimientos locales tienen prioridad sobre los dobles. Una tabla, respuesta, fecha, clave o esquema ausente produce error cuando se necesita. Las comprobaciones de permisos son simuladas. El intérprete no realiza llamadas reales, consultas a servidores ni operaciones de red.

## Lenguaje admitido

- `**FREE` en la primera línea, o columnas fijas con bloques delimitados por `/free` y `/end-free`. En libre se usa `;`, comentarios `//` y literales con comilla simple duplicada para escapar. Identificadores ASCII de hasta 64 caracteres, con letra inicial, letras, cifras y guion bajo.
- `DCL-S`, `INZ(expresión)`, `PACKED(p:s)`, `ZONED(p:s)`, `CHAR(n)`, `IND`. Precisión entre 1 y 63 y escala entre 0 y la precisión. Operaciones racionales exactas, truncamiento hacia cero al asignar y error por desbordamiento o división por cero. DSPLY y argumentos numéricos se muestran con hasta 63 fracciones decimales sin ceros finales. CHAR admite 1 a 65535 bytes ASCII, rellena a la derecha con espacios y trunca el extremo derecho.
- Asignación con `EVAL` opcional, paréntesis, `+ - * /`, concatenación con `+`, `= <> < > <= >=`, `NOT AND OR` con cortocircuito. Comparación de texto por orden de bytes ignorando espacios finales. `*IN01` a `*IN99` y `*INLR` comienzan en `*OFF`. LR es un indicador ordinario en este modelo.
- `IF/ELSE/ENDIF`, `SELECT/WHEN/OTHER/ENDSL`, `%DIV` con enteros, `DOW/ENDDO`, `DOU/ENDDO`, `EXSR` con `BEGSR/ENDSR` global, `CALLP nombre()` con `DCL-PROC/END-PROC` sin parámetros ni valor de retorno. Cada procedimiento tiene locales nuevos y acceso a globales. `RETURN` termina el programa o el procedimiento. Se rechaza RETURN en subrutinas y EXSR dentro de procedimientos.
- En fijo se ignoran las posiciones 1 a 5. La 6 identifica H, F, D, C o P y un asterisco en 7 indica comentario. D admite nombre 7–21, S en 24–25, longitud 33–39, tipo A/P/S/N en 40, decimales 41–42 e inicialización desde 44. C admite factor 1 en 12–25, operación 26–35, factor 2 en 36–49 y resultado 50–63. Las expresiones extendidas usan 36–80. Véanse [fijo](examples/fixed.rpgle) y [mixto](examples/mixed.rpgle).
- Indicadores con EVAL fijo, LEAVE, MONITOR con un ON-ERROR general para división por cero, desbordamiento decimal e índice fuera de rango. MOVE admite texto a la derecha y enteros hacia un destino numérico a cero.
- Estructuras sin superposición, subcampos fijos no cualificados, `DCL-DS` con `QUALIFIED` opcional, DIM de una dimensión desde 1, %CHECK y %SUBDT para días, meses o años de una fecha ISO.
- Procedimientos locales con `DCL-PI *N` con o sin retorno escalar. Se admiten parámetros escalares VALUE y CONST, referencias mutables a campos y referencias a estructuras con protección CONST. Los punteros de procedimiento locales usan %PADDR y EXTPROC con comprobación de firma. Se admiten MAIN y NOMAIN, EXPORT y opciones de diagnóstico básicas sin efectos de compilación.
- Plantillas `DCL-DS ... QUALIFIED TEMPLATE`, `LIKEDS` anidado, copia y CLEAR de estructuras del mismo tipo, %LOOKUP sobre matrices escalares, %CHAR, asignación mediante %SUBST, INT(10), ITER, ELSEIF y +=. Ejemplos en [pruebas de estructuras](tests/records.rs). Se usa una representación lógica de campos, sin superposición física, alias de elementos indexados ni representación binaria nativa.
- SQL admite `VALUES expresión INTO :campo` y cursores simples en libre o bloque fijo. La expresión usa la semántica del intérprete RPG. No hay motor Db2.
- Operaciones C implementadas en fijo — EVAL, ADD, SUB, MULT, DIV, Z-ADD, DSPLY, IF, ELSE, ENDIF, DOW, DOU, ENDDO, BEGSR, EXSR, ENDSR, CALLP, READ, WRITE y RETURN. También se admite MOVEL entre campos de texto, continuaciones de expresiones en columnas 36–80, un indicador de condición en 9–11 para operaciones simples y LOOKUP de igualdad con índice variable y resultado en columnas 75–76. La búsqueda del subconjunto probado comienza en el primer elemento. La prueba de columnas y guardas se encuentra en [cards.rs](tests/cards.rs).

- En fijo también se admiten SELECT, WHEN, OTHER, ENDSL, LEAVESR y TESTN con indicador de dígitos en 71–72. En libre se admiten VARCHAR ASCII sin relleno, %TRIM, %TRIMR, lectura con %SUBST y %REM para enteros.
- Sin declaración de archivo, CHAIN busca una clave simple en `indexed` por archivo, sin espacios finales. %FOUND admite el nombre de archivo opcional. CHAIN(E) expone la denegación mediante %ERROR. En fijo los indicadores de ausencia y error ocupan 71–72 y 73–74. UPDATE emite un efecto con las columnas de `outputs` o el subconjunto de %FIELDS. El índice de entrada es inmutable. Para claves compuestas se usa la modalidad con declaración de archivo descrita abajo. Hay ejemplos de datos y errores en [dispatch.rs](tests/dispatch.rs).

## Miembros, archivos y llamadas simuladas

Los [ejemplos fijo](examples/keyed-fixed.rpgle) y [libre](examples/keyed.rpgle) comparten [un escenario JSON](examples/keyed.json). Con las dependencias ya descargadas se pueden ejecutar sin red.

```sh
cargo run --offline --locked -- diff examples/keyed-fixed.rpgle examples/keyed.rpgle examples/keyed.json
cargo run --offline --locked -- run examples/cursor.rpgle examples/keyed.json
cargo test --offline --locked --test data
```

El primer comando devuelve igualdad, muestra 1, actualiza la cantidad de 7 a 8, vuelve a leer 8 y retrocede hasta la cantidad 19. El [programa de cursor](examples/cursor.rpgle) recibe 7, 19 y 33, muestra 42 tras cada llamada y finalmente muestra 100 al agotar las filas.

### Suministrar miembros y formatos

- En `members`, la clave exacta `LAB/QRPGLESRC,KEYS` corresponde a `/copy LAB/QRPGLESRC,KEYS`. El valor es el texto fuente que se inserta en esa posición. Se aceptan nombres entre comillas simples o dobles, sin espacios, y miembros anidados. El nombre se convierte a mayúsculas. No hay búsqueda en disco ni resolución por sufijo. El miembro hereda el modo de la fuente que lo incluye. La expansión admite 16 niveles, 2 000 000 bytes de trabajo y 1 000 000 bytes de salida.
- Para un formato cuyo nombre R coincide con el archivo se puede usar la lista `dds`. Para distinguir archivo y formato se usa el texto DDS bajo `members["DDS:BINS"]`, donde BINS es el archivo y BINREC es el formato. Usar una sola definición por identificador. El analizador DDS espera A en 6, R o K en 17 y nombre en 19–28. Los campos llevan longitud en 30–34, tipo en 35 y decimales en 36–37. Las K van después de los campos y su orden define la clave, con un máximo de 32 componentes distintos.
- `dcl-ds model extname('BINS') qualified template; end-ds;` define el diseño sin crear variables. `dcl-ds item likeds(model);` crea campos como `item.qty`. Sin TEMPLATE se crea la instancia al declarar y sin QUALIFIED los campos quedan en el ámbito global. Los esquemas se resuelven al ejecutar. La función pública `parse_dds` conserva su resultado de nombre y campos.
- Dentro de un procedimiento se admite `dcl-ds row extname('BINS') qualified; end-ds;` inmediatamente después de `END-PI`. Cada llamada crea su propia instancia. Dos procedimientos pueden reutilizar el nombre con distintos formatos. Se admite `LIKEDS(row)` local y el paso de una instancia DDS a una referencia de otra plantilla DDS con los mismos campos, tipos y orden. Las declaraciones dentro de ramas o bucles se rechazan.
- En Rust se deserializa el JSON a `Fixture`, se llama a `parse_with_members(source, &fixture.members)` y después a `program.run(&fixture)`. La CLI hace ambos pasos. Las firmas y el informe se conservan. Quien inspeccione el AST con patrones exhaustivos debe contemplar las variantes nuevas en `Op` y `Expr`.

### Acceso por clave

`dcl-f bins keyed usage(*update);` abre `tables.BINS` con campos globales DDS. Se admite entrada por defecto, `*INPUT`, `*UPDATE` y `*INPUT:*UPDATE`. La F fija admite nombre 7–16, I o U en 17, E en 22, K opcional en 34 y DISK desde 36. Cada fila debe contener exactamente las columnas del formato. Los archivos con clave requieren orden ascendente según tipos DDS, con duplicados permitidos. La validación consume un paso por fila y la búsqueda binaria consume un paso por iteración. Los archivos y los campos globales deben tener nombres inequívocos.

| Operación | Resultado en este modelo |
| --- | --- |
| `SETLL ('A':2) bins` | Posiciona antes de la primera clave mayor o igual. `%EQUAL` indica si el último SETLL halló igualdad. |
| `SETGT 'A' bins` | Salta todas las claves del prefijo A. Los dos posicionamientos admiten `*LOVAL` y `*HIVAL` para los extremos. |
| `READ`, `READP`, `READE` | La posición separa la fila anterior de la siguiente. READP retrocede y READ avanza. READE conserva la primera fila distinta para otro READ. Al fallar la lectura, `%EOF` se activa y se conservan los campos. |
| `CHAIN(N) ('A':2) bins` | Carga la primera coincidencia y deja la posición después de ella. El extensor N impide actualizar esa lectura. `%FOUND` indica éxito. |
| `UPDATE binrec %fields(qty)` | Requiere una lectura actualizable vigente. Registra las columnas seleccionadas o la fila completa si se omite %FIELDS. El cambio se ve en lecturas posteriores del mismo archivo en esa ejecución. Consume la lectura y rechaza cambios de clave. |

Las búsquedas aceptan prefijos, listas entre paréntesis separadas por dos puntos, `%KDS(item:2)` para los primeros dos subcampos escalares o `KLIST` con `KFLD` consecutivos en fijo. En fijo, los resultados de SETLL usan 71–72 para ausencia, 73–74 para error y 75–76 para igualdad. Las lecturas usan 75–76 para fin. `%FOUND`, `%EOF` y `%EQUAL` admiten nombre de archivo opcional. El extensor E expone denegaciones mediante `%ERROR`, y UPDATE(E) también permite detectar falta de lectura actualizable. Los errores de esquema, tipo y límites detienen la ejecución. Ejemplos de denegación en `deny` son `CHAIN:BINS`, `READ:BINS`, `UPDATE:BINREC` y `UPDATE:BINS`.

### Cursores y referencias

En libre o tarjetas `C/EXEC SQL`, `C+`, `C/END-EXEC`, se admite `DECLARE c CURSOR FOR SELECT area, qty FROM bins`, `OPEN c`, `FETCH c INTO :a, :n` y `CLOSE c`. Cada cursor lee las filas originales de `tables` en orden, independientemente de las posiciones o cambios RPG. SQLCODE vale 0 tras el éxito y 100 en fin de datos, conservando los destinos. Reabrir reinicia la posición. Las denegaciones `OPEN:C`, `READ:BINS`, `FETCH:C` y `CLOSE:C`, una apertura doble o usar un cursor cerrado producen errores. Se admite un predicado opcional `WHERE columna = :campo` con texto o número. El valor se captura al abrir, y cada fila examinada consume un paso. También se admiten `FETCH NEXT FROM c INTO :n` y el alias SQLCOD de SQLCODE. Una misma sentencia DECLARE puede volver a ejecutarse después de CLOSE. Una declaración distinta que reutiliza el nombre o la repetición con el cursor aún abierto da error.

### Consultas relacionales locales

[Ejemplo ejecutable](examples/relational.rpgle) con tablas y parámetros sintéticos. Ejecutar `cargo run --locked --offline -- run examples/relational.rpgle examples/keyed.json` devuelve B y luego A. La primera preparación de dependencias requiere `cargo fetch --locked` y un compilador de C para SQLite integrado.

- Se admite `EXEC SQL DECLARE nombre CURSOR FOR WITH ... SELECT ... ORDER BY CASE ... FOR READ ONLY;` en varias líneas. También se admiten DISTINCT, EXISTS, BETWEEN, joins, agregados y `SELECT ... INTO :destino FROM ...`. SELECT INTO conserva los destinos y devuelve SQLCOD 100 con cero filas. Más de una fila produce error.
- Las proyecciones simples y la igualdad directa con un parámetro siguen usando la ruta de valores RPG exactos. Las consultas más complejas usan SQLite en memoria con una instantánea al abrir. Se conservan los espacios de los parámetros CHAR, incluido un único blanco, y se usa la comparación RTRIM para permitir literales cortos. Una nueva apertura captura los parámetros actuales. El cursor se materializa en orden y FETCH avanza por ese resultado.
- El esquema procede de `members["DDS:NOMBRE"]` o del formato registrado. Sin esquema se usan las claves de la primera fila y se infieren enteros canónicos o texto. Una tabla vacía requiere DDS o una lista de columnas en `outputs`. Las operaciones numéricas de SQLite pueden convertir fracciones a coma flotante. Para importes exactos en consultas complejas conviene usar unidades enteras.
- La instantánea solo admite lectura. Se comprueban permisos READ y de cursor. Se aplica el presupuesto a cada fila cargada y cada 32 instrucciones de la máquina SQL, y se contabilizan los datos cargados y materializados. No se aceptan escrituras SQL, funciones no autorizadas, resultados NULL ni BLOB. La sintaxis y las reglas de comparación de SQLite pueden diferir de Db2. Ver [pruebas SQL](tests/query.rs), incluida una consulta de más de 600 tokens.

### Copia por correspondencia

`EVAL-CORR destino = origen;` copia entre estructuras con distintos formatos DDS. Busca los campos escalares por su ruta relativa, incluidos índices, aplica el tipo y ancho del destino y conserva los campos exclusivos de cada lado. Se validan todas las conversiones antes de escribir. Se rechazan operandos escalares, tipos incompatibles o estructuras sin coincidencias. Ver [pruebas en fijo y libre](tests/correspond.rs).

En fijo se admite CALL o CALLB con nombre estático y hasta 32 PARM consecutivos en la columna de resultado. En libre se admite un prototipo `DCL-PR ... EXTPGM('ADJUST')` con parámetros escalares por referencia y CONST. El doble `"calls":{"ADJUST":{"$2":"42"}}` registra los argumentos de entrada y escribe 42 en el segundo campo. Los parámetros omitidos conservan su valor. El simulador rechaza posiciones inexistentes, escrituras sobre CONST, tipos incompatibles y llamadas denegadas con `CALL:ADJUST`. Los dobles CALLP sin prototipo conservan las respuestas por nombre de campo. No hay enlace a servicios reales ni parámetros VALUE en EXTPGM. Los argumentos de estructura admiten respuestas por subcampo, como se detalla abajo.

Las [pruebas de datos](tests/data.rs) cubren diferencias entre fuentes, mutaciones, miembros anidados, formatos, archivos independientes, duplicados, errores, permisos, límites, reapertura SQL y referencias reenviadas. El modelo de archivos carece de bloqueo concurrente, persistencia, claves descendentes y formatos múltiples por archivo. Los efectos parciales de UPDATE contienen solo las columnas solicitadas. Para distinguir dos actualizaciones con idénticos valores parciales se puede observar también la clave o volver a leer los registros.

## Ensamblar unidades ILE en memoria

Desde la raíz, `cargo run --offline --locked --example assembly` compila el [ejemplo Rust](examples/assembly.rs). El [principal](examples/driver.rpgle) y el [servicio NOMAIN](examples/service.rpgle) incluyen una [interfaz compartida](examples/interface.rpgleinc) con /COPY e /INCLUDE. La salida esperada es `["1", "14", "14", "7"]`. La validación modifica una copia VALUE y el valor del principal sigue en 7.

```rust
use rpgiv_rs::{Fixture, link_modules};
let mut f = Fixture::default();
f.members.insert("LAB/SRC,API".into(),
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/interface.rpgleinc")).into());
let main = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/driver.rpgle"));
let service = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/service.rpgle"));
let program = link_modules(main, &[service], &f.members).unwrap();
let report = program.run(&f);
assert_eq!(report.error, None);
assert_eq!(report.output(), ["1", "14", "14", "7"]);
```

- `link_modules(main: &str, modules: &[&str], members: &Row)` devuelve `Result<Program, String>`. Recibe fuentes, hasta 31 servicios NOMAIN y los miembros en memoria. La CLI mantiene run y diff de una sola unidad. También se pueden reunir prototipos y procedimientos en una unidad con `parse_with_members`.
- Cada servicio puede tener auxiliares privados con el mismo nombre que los de otros servicios. Solo sus procedimientos EXPORT se publican por nombre. Los campos globales, archivos, plantillas y prototipos globales comparten espacio. Los prototipos y plantillas idénticos de los miembros comunes se unifican. Las definiciones incompatibles dan error. Se rechazan subrutinas BEGSR en los servicios. No se emulan grupos de activación.
- `dcl-pr amount int(10) extproc('TOTAL');` dirige la llamada al procedimiento exportado TOTAL. El alias también puede llamarse TOTAL. Se comprueban retorno, número de argumentos, tipo y modo. Se admiten IND, INT(10), otros escalares y procedimientos sin retorno. Los nombres se normalizan a mayúsculas. Las firmas locales se validan al registrar o llamar al prototipo. Los destinos ausentes se comprueban al usarlos, porque pueden corresponder a dobles suministrados en ejecución.
- `target=%paddr(amount)` resuelve el destino local del alias. Un prototipo `extproc(target)` usa ese puntero y verifica su firma. Los punteros son valores lógicos locales. Los parámetros LIKEDS anidados por referencia conservan la identidad del campo, CONST protege la referencia y VALUE copia los subcampos, incluidas las matrices escalares.
- Un símbolo literal sin implementación local admite un doble en `calls`. Por ejemplo, `{"CALC":{"$RETURN":"1","$1.QTY":"15"}}` devuelve IND verdadero y actualiza QTY del primer argumento. EXTPGM y CALLB admiten las mismas posiciones y rutas de estructura sin $RETURN. Las entradas de estructura se registran como texto JSON con claves de subcampos. Se rechazan escrituras sobre CONST y VALUE, retornos escalares ausentes y posiciones desconocidas. No se devuelven estructuras completas por valor desde una función.

### Campos, archivos y expresiones

- `dcl-s n like(model.num);` toma el tipo de un subcampo escalar. `%size(item)` calcula el ancho de intercambio de una instancia. Se puede ejecutar `%subst(buf:2:%size(item))=item;` y después `item=%subst(buf:2:%size(item));`. El texto recibido debe tener el ancho exacto. El formato ASCII sintético recorre el orden de declaración, con CHAR de ancho fijo, IND de una posición y decimales de tantas posiciones como dígitos, con escala implícita. Para negativos, el último dígito de 0 a 9 se sustituye por el carácter correspondiente de `}JKLMNOPQR`. Por ejemplo, -12.34 en 5P 2 se guarda como `0123M`. No equivale a los bytes packed de IBM i. No se empaquetan INT, VARCHAR ni punteros en registros. El máximo es 65 535 caracteres.
- `dcl-f bins keyed qualified;` separa los campos del archivo, por ejemplo `bins.qty`. `chain(n) ('A':2) bins received;` carga el receptor si coincide el formato completo. También se admite el nombre cualificado del formato para la lectura. Usar un receptor separado no habilita UPDATE en este modelo.
- `slot=*hival;` o `slot=*loval;` en libre o EVAL fijo asignan los extremos de PACKED y ZONED de escala cero. Con tres dígitos son 999 y -999. En `setgt ('A':slot) bins; readp bins;` el prefijo sigue siendo A si existe ese grupo y slot contiene el máximo. `SETGT *HIVAL` posiciona al final del archivo completo. Las escalas distintas de cero se rechazan en estas asignaciones.
- `FOR i=1 TO %ELEM(v);`, `FOR i=4 BY 2 DOWNTO 1;`, ENDFOR, ITER y LEAVE admiten contadores enteros y pasos positivos. El límite y paso se vuelven a evaluar. %ELEM cuenta elementos contiguos desde 1. `*ALL'9'` rellena CHAR o decimales de escala cero según el destino.
- `%dec(%trim(raw):4:0)` convierte texto decimal con punto y signo inicial opcional. MONITOR y ON-ERROR capturan texto inválido y desbordamiento. `%xlate('ab':'ba':text:2)` traduce simultáneamente a partir de la segunda posición. Solo se admiten alfabetos ASCII del mismo ancho.
- En fijo se admiten opciones H del subconjunto CTL-OPT, F DISK con QUALIFIED opcional, D con INT(10), LIKE, DS externa, PR y PI escalares, P con B o E en 24 y EXPORT desde 44, y operaciones C de bucle y RETURN con expresión. Las especificaciones I y O del ciclo automático producen un diagnóstico explícito. No se simula el ciclo con lecturas o escrituras implícitas.

Las [pruebas de enlace](tests/link.rs) incluyen controles negativos, dos auxiliares homónimos, llamadas por puntero a 16 niveles, rechazo del nivel 17, acceso por clave y comparación entre ensamble y fuente única. La ejecución con procedimientos reserva una pila de 16 MiB en un hilo acotado a la llamada. Se admiten hasta 128 niveles de evaluación de expresiones. El presupuesto de pasos se comparte entre las unidades.

### Límites frente a IBM i

Es un modelo parcial sin validación de conformidad contra un sistema IBM i. No implementa ciclo RPG, EBCDIC/CCSID, representación física packed/zoned, reglas completas de precisión intermedia, archivos externos reales, DDS con referencias, SQL general, matrices multidimensionales ni enlace binario de procedimientos externos. Los esquemas JSON sustituyen las definiciones de archivos. La gramática rechaza operaciones y diseños desconocidos. Tipos, campos y destinos de llamada se verifican al ejecutar cada ruta, por lo que una rama sin recorrer puede ocultar errores.

Se aceptan instrucciones ASCII y comentarios libres UTF-8 en fuentes de hasta 1 000 000 bytes y 128 tokens por sentencia RPG o 2048 por sentencia EXEC SQL. La ejecución admite 100 000 pasos por defecto, 32 marcos de llamada en el despachador iterativo (16 al entrar a procedimientos mediante el evaluador de funciones) y un presupuesto acumulado de 8 MiB para declaraciones y contenido de efectos. El presupuesto contabiliza 64 bytes por declaración no textual y el ancho para CHAR. No mide la memoria total del proceso, el JSON ni el tiempo de CPU. La CLI carga los archivos completos. Utilizar entradas de confianza.

## Aritmética y rendimiento

El motor representa los decimales habituales con un coeficiente entero de 64 bits y una escala de 0 a 18. Las operaciones comprueban el desbordamiento. Si una operación intermedia requiere mayor precisión, se conservan los dos operandos originales para calcular el resultado con fracciones de precisión arbitraria. La asignación sigue aplicando la escala y precisión declaradas. La división normal mantiene su valor racional hasta la conversión. Los indicadores sin modificar tienen el valor inicial apagado y solo se almacenan al escribirlos.

Quien inspeccione el AST desde Rust debe contemplar la nueva variante `Value::Small`. El método `Compact::rational()` devuelve su valor exacto para tratarlo igual que `Value::Num`. Los informes JSON conservan el formato anterior.

## Arquitectura y extensión

1. [fixed.rs](src/fixed.rs) normaliza columnas admitidas. [parser.rs](src/parser.rs) tokeniza, aplica precedencia y enlaza bloques y rutinas antes de ejecutar.
2. [lib.rs](src/lib.rs) expone el AST mediante `Program::statements()`. La máquina recorre instrucciones con saltos resueltos, pila explícita y conversiones en el destino.
3. [files.rs](src/files.rs) resuelve esquemas y mantiene posiciones y cambios por ejecución. [sql.rs](src/sql.rs) controla los cursores.
4. [host.rs](src/host.rs) concentra escenarios, permisos y efectos. [main.rs](src/main.rs) adapta archivos, JSON y códigos de salida.

Para añadir una operación, definir su variante de AST, reconocer los operandos y resolver su ejecución en la máquina. Si toca el entorno, modelar el dato en Fixture, comprobar permisos y registrar el efecto en orden. Añadir un caso con salida esperada independiente, una mutación que deba diferir y una prueba de rechazo para variantes pendientes.

## Pirámide de pruebas y propiedades

La suite combina pruebas unitarias del motor, integración en memoria y pruebas de extremo a extremo que ejecutan la CLI. Predominan las pruebas de integración por número de funciones. Las propiedades aumentan la variedad de entradas de la base y complementan los casos con resultados conocidos.

| Nivel | Comprobaciones | Ejecución offline |
| --- | --- | --- |
| Unitario | [Decimales y CHAR](src/properties.rs), [operaciones compactas frente a racionales](src/compact.rs) | `cargo test --locked --offline --lib` |
| Integración | [EVAL-CORR y cursores generados](tests/properties.rs), programas RPG sintéticos, formatos DDS, firmas y errores | `cargo test --locked --offline --test properties` para las propiedades |
| Extremo a extremo | CLI real, argumentos, JSON, códigos de salida y diferencias | `cargo test --locked --offline cli` |
| Suite completa | Todos los niveles y ejemplos de documentación | `cargo test --locked --offline` |

Las tres propiedades unitarias ejecutan 1024 casos cada una. Comprueban la ida y vuelta de decimales hasta escala 63, el truncamiento y desbordamiento con un cálculo independiente en i128, y la conservación del prefijo y el relleno de CHAR. Las dos propiedades de integración ejecutan 256 casos cada una por defecto. Una comprueba que repetir EVAL-CORR produzca el mismo resultado y conserve los campos exclusivos. La otra compara dos aperturas del mismo cursor con filas filtradas y ordenadas directamente en Rust, incluidos blancos, duplicados y resultados vacíos.

Se usan semillas fijas en la ejecución normal. Para variar la generación de forma reproducible se puede ejecutar lo siguiente.

```sh
PROPTEST_RNG_SEED=20261213 PROPTEST_CASES=4096 cargo test --locked --offline --lib properties
PROPTEST_RNG_SEED=20261213 PROPTEST_CASES=4096 cargo test --locked --offline --test properties
```

Cuando una propiedad falla, proptest reduce la entrada y guarda su semilla en [proptest-regressions](proptest-regressions). El caso de escala 63 detectó que el cero anterior al punto consumía indebidamente un dígito de precisión. Los casos generados cubren rangos acotados y no certifican equivalencia completa frente a IBM i.

## Pruebas de compatibilidad

Los [36 programas sintéticos](tests/cases) se comprueban contra [resultados numéricos conocidos](tests/compat.rs). Son 17 fijos, 2 mixtos y 17 libres. Los bucles miden orden y límites mediante acumuladores. Los casos SQL usan valores escalares. El alcance de esta batería no permite inferir compatibilidad con cualquier programa RPG.

```sh
cargo test --locked --test compat
cargo run --locked -- diff tests/cases/F10.rpgle tests/cases/L10.rpgle examples/observe.json
cargo run --locked -- run tests/cases/FIXCOPY.rpgle examples/observe.json
```

Ambos ejemplos producen el valor observado 55. Cambiar L10 por L100 en la comparación devuelve código 1 y permite inspeccionar 55 frente a 5050 aunque no haya eventos de salida.

## Verificación y rendimiento

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked --release --example measure
```

[Pruebas de semántica](tests/semantics.rs) y [escenarios, mutaciones y CLI](tests/host.rs) cubren cero, una y varias filas, orden, cambios tardíos, errores, denegaciones, límites y aislamiento.

Medición histórica de la versión inicial, previa a la ampliación de compatibilidad, en macOS arm64, Rust 1.96.0, compilación release. El [microbenchmark](examples/measure.rs) promedió 6,64 µs por análisis en 1000 repeticiones y 3,77 ms por ejecución de 1000 filas en 20 repeticiones tras un calentamiento, unas 265 500 filas/s. Cada ejecución genera 2001 eventos. Se excluyen arranque de la CLI, lectura de archivos y serialización JSON.
