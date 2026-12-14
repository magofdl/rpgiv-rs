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
| `dds` | Lista de textos DDS. Cada uno define un formato físico R y campos globales A, P o S sin palabras clave. Se admite tipo implícito según decimales. Los destinos de escritura siguen requiriendo `outputs`. |
| `entry` | Procedimiento local sin argumentos a invocar en un módulo `NOMAIN`. |
| `tables` | `READ stock` asigna la fila siguiente a campos declarados. Todas las filas deben tener las mismas claves. Al agotarse conserva los campos y activa `%EOF(stock)`. Consultar antes del primer READ da error. |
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
- En fijo se ignoran las posiciones 1 a 5. La 6 contiene D o C y un asterisco en 7 indica comentario. D admite nombre 7–21, S en 24–25, longitud 33–39, tipo A/P/S/N en 40, decimales 41–42 e inicialización desde 44. C admite factor 1 en 12–25, operación 26–35, factor 2 en 36–49 y resultado 50–63. Las expresiones extendidas usan 36–80. Véanse [fijo](examples/fixed.rpgle) y [mixto](examples/mixed.rpgle).
- Indicadores con EVAL fijo, LEAVE, MONITOR con un ON-ERROR general para división por cero, desbordamiento decimal e índice fuera de rango. MOVE admite texto a la derecha y enteros hacia un destino numérico a cero.
- Estructuras sin superposición, subcampos fijos no cualificados, `DCL-DS` con `QUALIFIED` opcional, DIM de una dimensión desde 1, %CHECK y %SUBDT para días, meses o años de una fecha ISO.
- Procedimientos locales con `DCL-PI *N` con o sin retorno escalar. Se admiten parámetros escalares VALUE y CONST, referencias mutables a campos y referencias a estructuras con protección CONST. Los punteros de procedimiento locales usan %PADDR y EXTPROC con comprobación de firma. Se admiten MAIN y NOMAIN, EXPORT y opciones de diagnóstico básicas sin efectos de compilación.
- Plantillas `DCL-DS ... QUALIFIED TEMPLATE`, `LIKEDS` anidado, copia y CLEAR de estructuras del mismo tipo, %LOOKUP sobre matrices escalares, %CHAR, asignación mediante %SUBST, INT(10), ITER, ELSEIF y +=. Ejemplos en [pruebas de estructuras](tests/records.rs). Se usa una representación lógica de campos, sin superposición física, alias de elementos indexados ni serialización del registro a bytes.
- SQL limitado a `VALUES expresión INTO :campo` en libre o bloque fijo. La expresión usa la semántica del intérprete RPG. No hay motor Db2.
- Operaciones C implementadas en fijo — EVAL, ADD, SUB, MULT, DIV, Z-ADD, DSPLY, IF, ELSE, ENDIF, DOW, DOU, ENDDO, BEGSR, EXSR, ENDSR, CALLP, READ, WRITE y RETURN. También se admite MOVEL entre campos de texto, continuaciones de expresiones en columnas 36–80, un indicador de condición en 9–11 para operaciones simples y LOOKUP de igualdad con índice variable y resultado en columnas 75–76. La búsqueda del subconjunto probado comienza en el primer elemento. La prueba de columnas y guardas se encuentra en [cards.rs](tests/cards.rs).

- En fijo también se admiten SELECT, WHEN, OTHER, ENDSL, LEAVESR y TESTN con indicador de dígitos en 71–72. En libre se admiten VARCHAR ASCII sin relleno, %TRIM, %TRIMR, lectura con %SUBST y %REM para enteros.
- CHAIN busca una clave simple en `indexed` por archivo, sin espacios finales. %FOUND admite el nombre de archivo opcional. CHAIN(E) expone la denegación mediante %ERROR. En fijo los indicadores de ausencia y error ocupan 71–72 y 73–74. UPDATE emite un efecto con las columnas de `outputs` o el subconjunto de %FIELDS. El índice de entrada es inmutable. No se simulan persistencia, bloqueo, claves compuestas ni transacciones. Hay ejemplos de datos y errores en [dispatch.rs](tests/dispatch.rs).

### Límites frente a IBM i

Es un modelo parcial sin validación de conformidad contra un sistema IBM i. No implementa ciclo RPG, EBCDIC/CCSID, representación física packed/zoned, reglas completas de precisión intermedia, archivos externos reales, F-spec, DDS con claves o referencias, cursores SQL, matrices multidimensionales ni enlace binario de procedimientos externos. Los esquemas JSON sustituyen las definiciones de archivos. La gramática rechaza operaciones y diseños desconocidos. Tipos, campos y destinos de llamada se verifican al ejecutar cada ruta, por lo que una rama sin recorrer puede ocultar errores.

Se aceptan instrucciones ASCII y comentarios libres UTF-8 en fuentes de hasta 1 000 000 bytes y 128 tokens por sentencia. La ejecución admite 100 000 pasos por defecto, 32 marcos de llamada (8 al evaluar funciones con retorno) y un presupuesto acumulado de 8 MiB para declaraciones y contenido de efectos. El presupuesto contabiliza 64 bytes por declaración no textual y el ancho para CHAR. No mide la memoria total del proceso, el JSON ni el tiempo de CPU. La CLI carga los archivos completos. Utilizar entradas de confianza.

## Aritmética y rendimiento

El motor representa los decimales habituales con un coeficiente entero de 64 bits y una escala de 0 a 18. Las operaciones comprueban el desbordamiento. Si una operación intermedia requiere mayor precisión, se conservan los dos operandos originales para calcular el resultado con fracciones de precisión arbitraria. La asignación sigue aplicando la escala y precisión declaradas. La división normal mantiene su valor racional hasta la conversión. Los indicadores sin modificar tienen el valor inicial apagado y solo se almacenan al escribirlos.

Quien inspeccione el AST desde Rust debe contemplar la nueva variante `Value::Small`. El método `Compact::rational()` devuelve su valor exacto para tratarlo igual que `Value::Num`. Los informes JSON conservan el formato anterior.

## Arquitectura y extensión

1. [fixed.rs](src/fixed.rs) normaliza columnas admitidas. [parser.rs](src/parser.rs) tokeniza, aplica precedencia y enlaza bloques y rutinas antes de ejecutar.
2. [lib.rs](src/lib.rs) expone el AST mediante `Program::statements()`. La máquina recorre instrucciones con saltos resueltos, pila explícita y conversiones en el destino.
3. [host.rs](src/host.rs) concentra escenarios, permisos y efectos. [main.rs](src/main.rs) adapta archivos, JSON y códigos de salida.

Para añadir una operación, definir su variante de AST, reconocer los operandos y resolver su ejecución en la máquina. Si toca el entorno, modelar el dato en Fixture, comprobar permisos y registrar el efecto en orden. Añadir un caso con salida esperada independiente, una mutación que deba diferir y una prueba de rechazo para variantes pendientes.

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
