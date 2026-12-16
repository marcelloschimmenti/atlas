# Proposte Nuova Icona ATLAS (Allineata al Nucleo v4.2)

Le quattro proposte seguenti allineano l'identità dell'app al **nuovo nucleo gassoso olografico** di `HoloOrb.tsx` / `style.css` (sfere traslucide ciano `#00e5ff`, viola `#a855f7` e ambra `#fbbf24`, cuore luminoso bianco-ghiaccio e pulviscolo stellare 360° su sfondo `#04090f`), con **margine di sicurezza centrato** per supportare senza tagli le maschere circolari/squircle di Android Adaptive Icons, iOS, macOS, Windows e Web/PWA.

````carousel
![Proposta 1 — Nucleo Gassoso Puro: fedele alle membrane Fresnel morbide del nuovo HoloOrb](./images/atlas_icon_v1_gaseous_pure.jpg)
<!-- slide -->
![Proposta 2 — Nucleo Gassoso + Onda Vocale: intrecci traslucidi con le 5 barre bianche di HoloOrb](./images/atlas_icon_v2_voice_core.jpg)
<!-- slide -->
![Proposta 3 — Icona App Ultra-Nitida (High Contrast): sfera vetro/plasma ad alta leggibilità OS](./images/atlas_icon_v3_crisp_app_icon.jpg)
<!-- slide -->
![Proposta 4 — Nebulosa & Corona Olografica: onde concentriche diffuse e pulviscolo 360 gradi](./images/atlas_icon_v4_aetheric_halo.jpg)
````

## Confronto rapido per piattaforma

| Proposta | Stile visivo | Fedeltà al nucleo `v4.2` | Leggibilità a `16–32 px` (Tray / Favicon) | Resa su Android Adaptive / iOS / Windows |
| :--- | :--- | :--- | :--- | :--- |
| **1. Nucleo Gassoso Puro** | Sfera di plasma morbida con correnti ciano/viola/ambra e cuore bianco | **Massima** (riproduce fedelmente `.gas-shell` + `.plasma-swirl` senza bordi rigidi) | **Buona** (glifo sferico luminoso pulito) | **Ottima** su squircle iOS/macOS e cerchio Android |
| **2. Nucleo + Onda Vocale** | Membrane gassose intrecciate + 5 barre vocali bianche centrali | **Molto alta** (riprende anche `.wave-bars` dell'HUD) | **Eccellente** (le 5 barre bianche restano nitide anche a `16 px` in tray/tab) | **Eccellente** come icona app assistente vocale su mobile & desktop |
| **3. Icona App Ultra-Nitida** | Sfera 3D vetro/plasma ad alto contrasto con arco ambra/viola e scintille | **Alta** (stilizzata e più scolpita per i launcher OS) | **Molto buona** (contrasto marcato tra guscio e nucleo) | **Eccellente** nella barra applicazioni Windows/macOS e Dock |
| **4. Nebulosa & Corona** | Sfera centrale con 3 onde concentriche morbide e stardust diffuso | **Alta** (richiama `.orb-glow-ring` + `.orb-stardust`) | **Discreta** (a `16 px` gli anelli esterni si attenuano) | **Ottima** ad alta risoluzione (`192–512 px`, splash/widget) |

> [!NOTE]
> Nessuna icona del repository (`src-tauri/icons/`, `static/`, `src-tauri/android-firetv/res/`) è stata ancora modificata. Appena scegli una proposta (o chiedi un ritocco, es. combinare lo stile di **3** con gli anelli di **4** o regolare dimensioni/colori), posso generare e sostituire automaticamente tutto il set multi-piattaforma (`icon.ico`, `icon.png`, `icon-192.png`, `icon-512.png`, `icon.svg` e tutti i `mipmap-*` Android + Adaptive Icons).
