# Arco Graph · Estrazione dalla prosa tecnica

Nel vault locale OneDrive il ramo `corpus-prose-pilot` (ID 5) parte dal ramo `corpus-projection` alla revisione 232. Sono stati rielaborati i 56 documenti già estratti, pari a 73,8 MB di originali. Una sola proiezione è cambiata, quella del PDF *Enterprise Application Patterns Using .NET MAUI*. Il ramo di prova contiene **45 relazioni e 52 citazioni** alla revisione 236. Le **39 relazioni e 46 citazioni** esistenti coincidono con quelle del ramo di partenza e della vista iniziale del fork, alla revisione 235.

## Relazioni aggiunte

| Soggetto | Relazione | Oggetto | Pagina PDF |
|---|---|---|---:|
| `BindableObject` | `implementa_interfaccia` | `INotifyPropertyChanged` | 21 |
| `LoginView` | `collega_comando` | `LoginViewModel.RegisterCommand` | 24 |
| `LoginViewModel` | `definisce_comando` | `LoginViewModel.RegisterCommand` | 24 |
| `LoginView` | `usa_behavior` | `EventToCommandBehavior` | 27 |
| `MauiNavigationService` | `implementa_interfaccia` | `INavigationService` | 40 |
| `SettingsViewModel` | `definisce_proprieta` | `SettingsViewModel.IdentityEndpoint` | 55 |

Le sei relazioni sono state confrontate con i relativi passaggi. L’indice del PDF e il passaggio che descrive una proprietà con una classe proprietaria non esplicitata non producono relazioni. La ripetizione dell’estrazione del PDF riusa la stessa revisione. La ricerca «servizio» restituisce gli stessi 13 passaggi nei due rami.

Il pilota usa regole per frasi affermative di prosa tecnica. Riconosce collegamenti fra vista e comando dichiarato, proprietà attribuite a un ViewModel, uso di behavior e implementazione di interfacce. Una frase con «This class» viene risolta solo se la frase precedente, nello stesso paragrafo, identifica una sola classe usata dall’applicazione. Il supporto per formulazioni italiane esplicite è verificato con un esempio di test. Il pilota misura la corrispondenza con la fonte delle sei relazioni aggiunte. La copertura delle relazioni possibili nei 56 documenti resta da misurare.

[Guida operativa](uso-arco-graphd.md) · [Board](board-sviluppo.html)
