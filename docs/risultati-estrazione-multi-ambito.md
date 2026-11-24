# Arco Graph · Estrazione multi-ambito

Sul vault Fjall locale OneDrive sono stati rielaborati **56 documenti**, pari a **73,8 MB** di originali. Il ramo di prova `corpus-prose-multi` (ID 6) parte da `corpus-prose-pilot` alla revisione 236. La vista iniziale del fork alla revisione 237 riproduce quella del padre.

| Vista | Relazioni | Citazioni |
|---|---:|---:|
| Ramo di partenza, revisione 236 | 45 | 52 |
| Prima estrazione su tutto il corpus, revisione 252 | 72 | 97 |
| Build finale, revisione 254 | **74** | **101** |

La build finale aggiunge **29 relazioni** e **49 citazioni**. Gli archi precedenti conservano soggetto, predicato, oggetto e coordinate delle fonti. Il ramo di partenza e le viste storiche sono stati riaperti e verificati. La ripetizione dell’estrazione dei 56 documenti ha conservato tutti gli UID e le revisioni delle proiezioni, con **zero errori di importazione**.

## Verifica sul campione

Le annotazioni per **12 documenti** sono state salvate prima della prima compilazione. Otto documenti sono stati usati per le iterazioni di sviluppo. Le quattro fonti riservate sono state estratte per la prima volta con un binario congelato dopo le prove sugli otto documenti. Lo stesso operatore ha eseguito l’annotazione e lo sviluppo. [Annotazioni con i documenti e le posizioni attese](campione-estrazione-multi-ambito.json)

L’unità di misura è la tripla per documento. Una tripla conta come corretta quando almeno una citazione coincide con la pagina o riga annotata. La precisione è la quota di triple estratte corrette. Il recupero è la quota di triple attese ritrovate, limitatamente ai quattro predicati annotati.

| Documenti riservati | Attese | Corrette | Errate | Mancate |
|---|---:|---:|---:|---:|
| Guida MCP | 2 | 2 | 0 | 0 |
| Guida errori RiBa CBI | 2 | 2 | 0 | 0 |
| Manuale KY-004 | 3 | 3 | 0 | 0 |
| Manuale DHT11 | 4 | 4 | 0 | 0 |
| **Totale** | **11** | **11** | **0** | **0** |

**Precisione 100% e recupero 100%**, sopra le soglie dell’85% e del 60%. Il risultato è identico nella prima verifica riservata e nella build finale. Sugli otto documenti di sviluppo la versione finale ha recuperato **12 relazioni attese su 12**. Il campione misura dichiarazioni esplicite in quattro categorie. La copertura delle altre relazioni nel corpus resta da misurare.

## Errori trovati e correzioni

Il primo passaggio completo ha attribuito due citazioni SPI alla pagina 2 dei manuali ESP32 DevKit, che contiene l’indice. La build finale esclude quelle pagine, conserva citazioni SPI dal corpo del testo e recupera due relazioni I2C riconoscendo la separazione tipografica `I2 C` nei PDF. Le correzioni hanno riguardato documenti esterni al campione. Le due versioni restano interrogabili alle rispettive revisioni.

## Relazioni aggiunte

Le posizioni indicano pagine fisiche per i PDF e righe originali per i Markdown.

| Soggetto | Relazione | Oggetto | Fonti e posizione |
|---|---|---|---|
| `Enterprise-Application-Patterns-Using-.NET-MAUI (1)` | `documenta_protocollo` | `HTTP` | Enterprise-Application-Patterns-Using-.NET-MAUI (1).pdf p. 64, 67, 68 |
| `Enterprise-Application-Patterns-Using-.NET-MAUI (1)` | `documenta_protocollo` | `TCP` | Enterprise-Application-Patterns-Using-.NET-MAUI (1).pdf p. 64 |
| `Enterprise-Application-Patterns-Using-.NET-MAUI (1)` | `documenta_protocollo` | `AMQP` | Enterprise-Application-Patterns-Using-.NET-MAUI (1).pdf p. 64 |
| `RiBa CBI` | `ha_record_coda` | `EF` | CBI-RIB-001_6_02.pdf p. 6, 16 · Errori_frequenti_RiBa_CBI.pdf p. 2 |
| `RiBa CBI` | `ha_record_testata` | `IB` | CBI-RIB-001_6_02.pdf p. 6, 16 · Errori_frequenti_RiBa_CBI.pdf p. 1 |
| `AZ003_A_1-6_IT_B078J78R45_1` | `documenta_protocollo` | `I2C` | AZ003_A_1-6_IT_B078J78R45_1.pdf p. 5, 6, 28, 40 |
| `AZ169_A_10-4_IT_B01N3B8JMN_59cbc137-b9bd-44fe-aaa1-228103883d6e` | `documenta_protocollo` | `I2C` | AZ169_A_10-4_IT_B01N3B8JMN_59cbc137-b9bd-44fe-aaa1-228103883d6e.pdf p. 6, 8 |
| `AZ169_A_10-4_IT_B01N3B8JMN_59cbc137-b9bd-44fe-aaa1-228103883d6e` | `documenta_protocollo` | `SPI` | AZ169_A_10-4_IT_B01N3B8JMN_59cbc137-b9bd-44fe-aaa1-228103883d6e.pdf p. 5 |
| `ESP32_RFID_Clock_System_Complete_Documentation` | `documenta_protocollo` | `I2C` | ESP32_RFID_Clock_System_Complete_Documentation.md r. 64 |
| `ESP32_RFID_Clock_System_Complete_Documentation` | `documenta_protocollo` | `SPI` | ESP32_RFID_Clock_System_Complete_Documentation.md r. 71 |
| `MFRC522_ESP32_nanoFramework_Guide` | `documenta_protocollo` | `I2C` | MFRC522_ESP32_nanoFramework_Guide.md r. 85 |
| `MFRC522_ESP32_nanoFramework_Guide` | `documenta_protocollo` | `SPI` | MFRC522_ESP32_nanoFramework_Guide.md r. 36, 86 |
| `MCP illustrated guidebook` | `documenta_protocollo` | `SSE` | MCP illustrated guidebook.pdf p. 46 |
| `MCP illustrated guidebook` | `documenta_protocollo` | `stdio` | MCP illustrated guidebook.pdf p. 52 |
| `KY-004/-` | `ha_funzione_pin` | `massa` | AZ134_B13-10_IT_B089QK4XLR.pdf p. 5 |
| `KY-004/S` | `ha_funzione_pin` | `segnale` | AZ134_B13-10_IT_B089QK4XLR.pdf p. 5 |
| `KY-004/VCC` | `ha_funzione_pin` | `alimentazione` | AZ134_B13-10_IT_B089QK4XLR.pdf p. 5 |
| `AZ216_A2-5_IT_B01M28JAAZ_52af1098-04f4-4aa1-be36-2f0e6b0e387d` | `documenta_protocollo` | `SPI` | AZ216_A2-5_IT_B01M28JAAZ_52af1098-04f4-4aa1-be36-2f0e6b0e387d.pdf p. 5, 6, 15, 16 |
| `DHT11/DATA` | `ha_funzione_pin` | `dati` | DHT11 Temperatursensor_IT.pdf p. 6 |
| `DHT11/GND` | `ha_funzione_pin` | `massa` | DHT11 Temperatursensor_IT.pdf p. 6 |
| `DHT11/NC` | `ha_funzione_pin` | `non connesso` | DHT11 Temperatursensor_IT.pdf p. 6 |
| `DHT11/VCC` | `ha_funzione_pin` | `alimentazione` | DHT11 Temperatursensor_IT.pdf p. 6 |
| `ESP32-DevKitCV2_IT` | `documenta_protocollo` | `I2C` | ESP32-DevKitCV2_IT.pdf p. 9, 13 |
| `ESP32-DevKitCV2_IT` | `documenta_protocollo` | `SPI` | ESP32-DevKitCV2_IT.pdf p. 5, 10 |
| `ESP32-DevKitCV2_IT` | `documenta_protocollo` | `UART` | ESP32-DevKitCV2_IT.pdf p. 11, 13 |
| `ESP32-DevKitCV4_IT` | `documenta_protocollo` | `I2C` | ESP32-DevKitCV4_IT.pdf p. 9, 12 |
| `ESP32-DevKitCV4_IT` | `documenta_protocollo` | `SPI` | ESP32-DevKitCV4_IT.pdf p. 5, 10 |
| `ESP32-DevKitCV4_IT` | `documenta_protocollo` | `UART` | ESP32-DevKitCV4_IT.pdf p. 11, 12 |
| `nanoFramework_OLED_Clock_Guide` | `documenta_protocollo` | `I2C` | nanoFramework_OLED_Clock_Guide.md r. 12 |

## Controlli di accesso, fork e storico

Il test di riapertura importa un protocollo pubblico, crea un fork, importa un secondo protocollo in un ramo Secret con scope e aggiorna il documento pubblico. La vista corrente espone il nuovo protocollo. Il fork e la revisione storica conservano il precedente con le coordinate originali. Il ramo riservato è accessibile con anello e scope autorizzati. La ripetizione della scrittura riusa la revisione.

Verificati 41 test release del workspace, Clippy con avvisi trattati come errori, formato Rust e collegamenti della board.

Per consultare il ramo di prova con la configurazione del vault locale, usare il comando seguente.

```sh
arco-graphd cli config.json catalogo call corpus_relations '{"vault":"corpus","branch":6,"revision":254,"limit":1000}'
```

[Board di sviluppo](board-sviluppo.html) · [Guida operativa](uso-arco-graphd.md)
