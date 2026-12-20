# Typst IDE

IDE locale per [Typst](https://typst.app) 0.15.1: editor, anteprima in tempo
reale ed esplora progetto, senza account. Un solo eseguibile che apre
l'interfaccia nel browser.

## Requisiti di build

| Cosa | Versione / comando |
|---|---|
| Rust | 1.92 o successiva |
| Node.js | 22.12 o successiva |
| Target WASM | `rustup target add wasm32-unknown-unknown` |
| wasm-bindgen | `cargo install wasm-bindgen-cli --version 0.2.130` |
| Linux | compilatore C, `pkg-config`, header di OpenSSL (`libssl-dev`) |

## Build ed esecuzione

```sh
./scripts/build.sh                 # eseguibile e archivio in dist/
dist/typst-ide-*/typst-ide [CARTELLA] [--port N] [--no-open]
```

Senza `CARTELLA` si riapre l'ultimo progetto. L'indirizzo stampato contiene un
token: va usato quello. Si chiude con Ctrl+C.

## Sviluppo

```sh
cd frontend && npm ci && npm run build && cd ..   # WASM e frontend
cargo test --workspace

# frontend con ricarica automatica:
TYPST_IDE_TOKEN=dev cargo run -p ide-server -- examples/demo --port 7878 --no-open
cd frontend && npm run dev          # http://127.0.0.1:5173/#token=dev
```

## Scorciatoie

| Tasti | Azione |
|---|---|
| Ctrl+S | salva subito (c'è anche il salvataggio automatico) |
| Ctrl+F, Ctrl+H | cerca e sostituisci |
| Ctrl+/ | commenta |
| Ctrl+Spazio | completamento |
| Ctrl+clic | vai alla definizione |
| Ctrl+J | mostra il cursore nell'anteprima |
| Doppio clic sull'anteprima | vai al sorgente |
| Ctrl+B | mostra o nascondi i file |
| Ctrl+rotella sull'anteprima | zoom |
| F2, Canc (nell'albero) | rinomina, elimina |

## Dati e rete

- Impostazioni e progetti recenti: `~/.config/typst-ide/state.json` su Linux.
  Nella cartella di progetto non viene aggiunto nulla.
- I pacchetti `@preview` si scaricano al primo uso e finiscono nella stessa cache
  della CLI di Typst; poi funzionano offline.
- La rete serve solo per scaricare i pacchetti e, completando
  `#import "@…`, l'indice dei loro nomi.
- L'eliminazione usa il cestino di sistema.

## Sicurezza

Il server ascolta solo su `127.0.0.1`, richiede il token, controlla `Host` e
`Origin` e non esce dalla cartella di progetto per le operazioni sui file. Il
selettore dei progetti elenca le cartelle di tutto il disco. Su un computer
condiviso, gli altri utenti possono leggere il token dall'elenco dei processi
mentre viene aperto il browser: usare `--no-open`.

## Struttura

| Cartella | Contenuto |
|---|---|
| `crates/ide-core` | `World`, compilazione, servizi IDE, filesystem: indipendente dal trasporto (riusabile in Tauri tramite `Engine`) |
| `crates/ide-server` | server `axum`, WebSocket, frontend incorporato |
| `crates/syntax-wasm` | parser di Typst per evidenziazione e rientro |
| `frontend` | TypeScript, CodeMirror 6, Vite |

## Limiti noti

- Provato solo su Linux; Windows e macOS non sono stati verificati.
- Typst non permette di interrompere una compilazione: quella in corso finisce,
  poi si compila l'ultima versione del testo.
- Due schede del browser sullo stesso server non si sincronizzano il testo.
- I collegamenti simbolici a cartelle non vengono espansi nell'albero.

## Menu delle applicazioni (Linux)

```sh
./scripts/build.sh && ./scripts/install-linux.sh
```

Aggiunge «Typst IDE» al menu, solo per il tuo utente. Il server resta acceso dopo la
chiusura della finestra: per fermarlo, clic destro sulla voce → «Chiudi il server».
Per rimuovere tutto: `./scripts/install-linux.sh --uninstall`.

## Licenza

[MIT](LICENSE). Progetto indipendente, non affiliato a Typst.

L'archivio prodotto da `scripts/build.sh` include `THIRD-PARTY-NOTICES.txt`, con le
note di licenza di dipendenze, font e altri dati incorporati.
