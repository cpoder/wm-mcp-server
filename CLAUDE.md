# webMethods IS — playbook anti-erreurs (flow services via MCP)

Ce projet pilote un Integration Server via le serveur MCP `webmethods-is`
(binaire `mcp-server-rs/target/release/wm-mcp-server`, cible `http://localhost:5555`).
Objectif de ce fichier : éviter les erreurs 500 récurrentes lors de la
création / modification / suppression de flow services.

## Règle d'or : lire la doc embarquée AVANT d'écrire du JSON

Le serveur MCP expose des **ressources** (`ReadMcpResourceTool`). Avant toute
création de flow non triviale, lis dans l'ordre :

1. `wm://docs/flow-language-reference` — format WmPath, types d'étapes, règles de mapping
2. `wm://docs/putnode-examples` — exemples de JSON `put_node` testés et fonctionnels
3. `wm://docs/builtin-services` — signatures des services `pub.*` que tu vas invoquer
4. `wm://docs/flow-steps-reference` — sémantique INVOKE/BRANCH/LOOP/MAP/SEQUENCE/REPEAT/EXIT
5. `wm://docs/adapter-connection-reference` — connexions adaptateur (JDBC & co.)
6. `wm://docs/adapter-service-reference` — uniquement pour les services adaptateur JDBC

Ne devine JAMAIS un chemin de service IS ni la structure d'un nœud. Si tu n'es
pas sûr d'un format, **lis un nœud existant qui marche** avec `node_get` et
sers-t'en de modèle.

## Modèle mental : `flow_service_create` ≠ un flow utilisable

- `flow_service_create` (et `service_create`) ne crée qu'une **coquille vide**
  (aucune signature, aucune logique). Ce n'est PAS suffisant.
- Le vrai outil est **`put_node`** (API IS `putNode`) : il crée/met à jour le
  service complet (signature `sig_in`/`sig_out` + arbre `flow`). Un seul
  `put_node` suffit : **l'outil crée lui-même la coquille** quand le nœud
  n'existe pas (`serviceAdd` pour un flow, `makeNode` pour un doc type et sur les
  serveurs qui restreignent `serviceAdd`), parce
  que sur IS 12.1 (`watt.server.ns.lockingMode=full`) `putNode` verrouille le
  nœud avant d'écrire et échoue sinon avec `[ISS.0081.9001] Node ... does not
  exist` à `nsimpl.lockNode`. Les **dossiers** parents, eux, doivent exister.
- Après l'écriture, `put_node` **relit le nœud et compare le nombre d'étapes
  par type** avec ce qui a été envoyé (`verification` dans la réponse). Un
  déficit est une erreur : IS supprime en silence toute étape dont il ne
  connaît pas le `type` ou les clés (voir RETRY / `evaluate-labels` plus bas).
  L'arbre est aussi validé AVANT l'envoi : `REPEAT`, `TRY`, `label-expressions`…
  sont refusés avec la bonne orthographe.
- `node_get` renvoie le vrai arbre `flow.nodes` (lecture en XML côté IS) : c'est
  le modèle à copier quand un format est incertain.

## Ordre des opérations (checklist — respecte-la, c'est ce qui évite les 500)

1. **Package** : vérifie qu'il existe, est activé et inscriptible
   (`package_list` / `package_info`). Sinon `package_create`.
2. **Dossiers parents** : crée chaque dossier de l'arborescence AVANT le service
   (`folder_create`, un appel par niveau — les parents ne sont pas créés
   implicitement). Un `put_node` dans un dossier inexistant échoue avec
   `[ISS.0081.9001] Node ... does not exist`.
   **Arborescence** : le namespace IS est **commun à tous les packages**, donc un
   package possède exactement **un dossier racine, son nom en minuscules**, et
   tout le reste est imbriqué dessous :
   `PetstoreAPI` → `petstoreapi`, puis `petstoreapi.api`, `petstoreapi.adapter`.
   Un nom composé se découpe en segments (`WxEdiAddon` → `wx.edi.addon`).
   Créer `api` ou `services` directement à la racine du package est une erreur :
   ces noms génériques entrent en collision avec les autres packages.
3. **Document types** : si ta signature ou tes mappings utilisent des champs
   RecordRef (type 4) ou des doc types, **crée-les d'abord**
   (`document_type_create` puis `put_node` pour les champs). Référencer un doc
   type inexistant fait planter le compilateur de flow → 500.
4. **Service** : `put_node` avec le `node_data` complet (voir règles ci-dessous).
5. **Vérifie** : la réponse de `put_node` contient `verification.status = ok`
   (comptage des étapes relues) ; puis `service_invoke` avec un jeu d'essai
   (une erreur revient avec `isError` et un corps structuré `error` /
   `errorType` / `at` / `cause`). Ne considère jamais « créé » = « marche ».

## Règles de contenu `put_node` (sources fréquentes de 500)

- **Jamais de préfixe avec le nom du package (LA cause des 500)** : `node_nsName`
  est un chemin de **dossiers** + service (`dossier.sousDossier:service`) ; il ne
  contient JAMAIS le nom du package, lequel va uniquement dans `node_pkg`.
  Correct : `node_nsName = monpackage.commandes.api:creer` + `node_pkg = MonPackage`.
  FAUX : `node_nsName = MonPackage.commandes.api:creer` → 500. Même règle pour
  `folder_create`, `document_type_create`, `node_delete` : le chemin ne contient
  jamais le package.
  La raison : chaque segment du chemin est un **dossier qui doit déjà exister**.
  `MonPackage` (PascalCase) est un package, pas un dossier → `[ISS.0081.9001]`.
  `monpackage` en minuscules marche parce que c'est le dossier racine que tu as
  créé à l'étape 2.
- **Identité** : `node_nsName` = `"dossier.sousDossier:nomService"`, `node_pkg`
  = nom du package, `node_type` = `"service"`, `svc_type` = `"flow"`,
  `svc_subtype` = `"default"`, `svc_sigtype` = `"java 3.5"`.
- **Signature** : `sig_in` et `sig_out` DOIVENT porter
  `javaclass: "com.wm.util.Values"`.
- **WmPath** : `/champ;type;dim` où **type** = `1` String, `2` Record (anonyme),
  `3` Object, `4` RecordRef (doc type typé) ; **dim** = `0` scalaire, `1` tableau,
  `2` table 2D. Exemples : `/nom;1;0`, `/lignes;2;1`,
  `/comptes;4;1;pkg.doctypes:compte`.
- **LOOP sur tableau de records** : le MAPCOPY/MAPSET interne DOIT utiliser le
  type **4 (RecordRef)** avec le qualificateur de doc type, pas le type 2 :
  `"/comptes;4;0;pkg.doctypes:compte/nomClient;1;0"` (dim=0 = élément courant
  de l'itération).
- **MAPSET constante** : fournis la charge XML
  `data: "<Values version=\"2.0\"><value name=\"xml\">valeur</value></Values>"`
  avec `d_enc: "XMLValues"`, `mapseti18n: "true"`.
- **INVOKE** : mets `validate-in: "$none"` et `validate-out: "$none"` sauf besoin
  contraire. Les mappings INPUT/OUTPUT vont dans des `MAP` mode `INPUT`/`OUTPUT`
  enfants du nœud INVOKE.
- **TRY/CATCH** : ce sont des SEQUENCE **frères adjacents** (`"form": "TRY"` /
  `"form": "CATCH"`) ; à l'intérieur du TRY, déclenche le CATCH avec
  `EXIT from="$parent" signal="FAILURE"`. Les types `TRY`/`CATCH` n'existent pas.
- **REPEAT = type `RETRY`** : `{"type":"RETRY","count":"3","backoff":"5",
  "repeat-on":"FAILURE"|"SUCCESS"}` (flow.xml `<RETRY COUNT BACK-OFF LOOP-ON>`).
  `"type":"REPEAT"`, `repeat-interval`, `back-off` sont ignorés en silence
  (le nœud ET son sous-arbre disparaissent) ; `put_node` les refuse désormais.
- **BRANCH sur expressions** : clé **`evaluate-labels: "true"`** (pas
  `label-expressions`, ignorée → `[ISC.0049.9009] Missing required property
  switch` à l'exécution) ; pas de `switch` en mode expression ; `EXIT
  from="$loop"` dans une BRANCH marche dans LOOP comme dans RETRY.
- **Nettoyage** : après un LOOP, `MAPDELETE` les tableaux temporaires hors de la
  sortie.
- **putNode remplace tout le nœud** : un service flow partiel (juste une
  propriété, ou sans `flow`) EFFACE sa logique ; `put_node` refuse donc un
  payload sans `flow` pour un flow existant (`"flow": {"type":"ROOT","nodes":[]}`
  explicite pour le vider exprès). Sur un service existant, IS
  remet à zéro les clés absentes (`auditoption` → 0 = Never, `auditsettings`,
  `node_comment`…) et IGNORE `stateless`, `caching`, `cache_ttl`, `prefetch*`,
  `retry_max`, `retry_interval`, `allowedHTTPMethods`, `svcInvkURLAlias`.
  `put_node` (2.15) fusionne le node.ndf stocké (`exportNode`) pour les clés
  non envoyées (`preserved_properties`) et applique ces propriétés d'exécution
  via `wm.server.services:serviceInfoSet` puis relit (`runtime_properties`).
  Relecture ultérieure : `node_get` → `stored_properties` (getNode ne les montre pas).
  Gros JSON générés : `node_data_file` (un nœud ou un tableau ordonné).
- **Verrous** (`watt.server.ns.lockingMode=full`, défaut MSR) : IS verrouille
  tout nœud créé ou écrit au nom du compte MCP et ne le relâche jamais (un
  collègue Designer sous un autre compte le voit « locked by another user »).
  `put_node`, `folder_create`, `ns_dep_refactor` et `streaming_trigger_create`
  rendent le verrou qu'ils ont pris (`lock: released`, `locks_released` ; un
  verrou que tu tenais avant est gardé). Les autres outils de création
  (adaptateurs, doc types générés, `flow_service_create`…) le laissent : finis
  par `node_unlock` (`folder` = racine du package, `dry_run` d'abord). Le
  compte est souvent partagé : ne libère que tes propres dossiers.
- **Audit d'un service** : `service_audit_get` / `service_audit_set`, jamais un
  putNode fait main. `auditoption` "1" = Always, "2" = top-level seulement (un
  service appelé par un autre flow n'est PAS audité), "0" = Never ; l'agent IBM
  E2E ne trace que `1` + start/stop/error.

## Quand un appel échoue : LIS le message, ne réessaie pas à l'aveugle

Le serveur MCP remonte désormais le **corps de la réponse IS** dans l'erreur
(format `HTTP 500: <détail webMethods>`). Ce détail est la cause réelle —
exploite-le au lieu de relancer un JSON identique. Correspondances fréquentes :

| Indice dans le corps | Cause probable | Correctif |
|---|---|---|
| `... does not exist` / `unknown node` sur un doc type | RecordRef vers doc type absent | crée le doc type d'abord (étape 3) |
| `folder` / parent introuvable | dossier parent manquant | `folder_create` d'abord |
| `NullPointerException` côté compilateur flow | WmPath mal formé / type incohérent | revérifie `;type;dim` et `javaclass` |
| `already exists` | nœud déjà présent | `node_get` pour comparer, ou supprime/mets à jour |
| `not writable` / package désactivé | package read-only/désactivé | active le package, ou choisis-en un autre |
| `has dependents` à la suppression | d'autres nœuds référencent celui-ci | `ns_dep_get_dependents` avant `node_delete` |
| `[ISC.0081.9009] No package specified` en supprimant un dossier | `deleteNode` sans `node_pkg` | `node_delete` ≥ 2.15 l'envoie (paramètre `package`, déduit sinon) |
| `[ISC.0049.9009] Missing required property switch` à l'exécution | BRANCH écrite avec `label-expressions` (clé ignorée) | utilise `evaluate-labels` |
| `verification.status = mismatch` dans la réponse `put_node` | étape/clé inconnue d'IS supprimée en silence | lis `missing`, corrige le type/la clé (RETRY, evaluate-labels…) |
| `[ART.117.4030] Unable to create adapter service` (server.log) après un 200 | propriété du mauvais type Java (tableau vide → `Object[]`, nombre JSON) | omets les tableaux vides, chaînes pour int/boolean ; `adapter_service_create` vérifie maintenant l'existence |
| `[ART.114.243] ... "original" is null` sur un lookup `updateColumnNames` | dépendance `*tables.columnInfo` passée en chaîne brute | `values: [["<columnInfo>"]]` (tableau imbriqué) |
| audit / E2E perdu après un redéploiement | putNode remet `auditoption` à 0 quand la clé est absente | `put_node` ≥ 2.15 la préserve ; sinon `service_audit_set` |
| `stateless` / `retry_max` / `allowedHTTPMethods` sans effet | putNode ignore ces clés | `put_node` ≥ 2.15 passe par `serviceInfoSet` (voir `runtime_properties`) |
| `[ISS.0179.9201] Trigger must contain an 'Invoke' or 'Forward' step` à l'activation | `target` placée dans `process[]` | `streaming_trigger_create`, ou `target` au niveau du trigger |
| `node_get` trouve encore les dossiers d'un package supprimé | IS les garde en mémoire, sans package, absents du disque, jusqu'au redémarrage | rien à faire : `folder_create` dans un package les réutilise (ensuite `node_delete` avec ce package les supprime) |
| `NSFilter.securityFilter` NPE « nsNode is null » sur `ns_dep_search` / `ns_dep_get_unresolved` | un nœud supprimé sur le disque (rm) sans l'API : son nom reste dans l'index de dépendances jusqu'au redémarrage (et `createTrigger` sur ce nom lève une NPE) | ne jamais supprimer un nœud à la main : `node_delete` / `streaming_trigger_delete` ; sinon redémarrage |
| `[ISS.0179.9008] alias already exists` à chaque `package_reload` | alias streaming dans le même package que ses triggers, resté enregistré au runtime sans package | `disableConnectionAlias` + `deleteConnectionAlias`, restaurer `streaming.cnf`, recharger ; ou mettre l'alias dans un autre package |
| tâche planifiée : `[ISS.0084.9004] Access Denied` dans `lastError`, ou intervalle ×1000, ou départ immédiat | `addTask` : `interval` en SECONDES, `runAsUser` absent = aucun droit, clés `start-date`/`start-time` (`yyyy/MM/dd`) — `startDate` est ignoré en silence | `scheduler_task_add` ≥ 2.15 corrige tout (runAsUser = compte MCP par défaut, relecture, première exécution attendue si < 60 s) |
| `[ISC.0049.9031] Global Variable X does not exist` à l'exécution | MAPSET `globalVariables` : variable globale absente, ou (avec `variables` aussi) variable du pipeline absente — le pipeline l'emporte sur la globale de même nom | `global_var_add`, ou alimente le pipeline ; `ns_dep_get_unresolved` distingue les deux cas |

## Connexions adaptateur JDBC (≠ pools JDBC)

Un **pool JDBC** (`jdbc_pool_*`) sert à l'IS lui-même (ISCoreAudit, TN, xref).
Une **connexion adaptateur** (`adapter_connection_*`) est un nœud JCA dans un
package : c'est la seule chose sur laquelle `adapter_service_create` peut
s'appuyer. Le vocabulaire des pools (url, uid, pwd, drivers, mincon/maxcon)
n'existe pas dans `connection_settings`.

Séquence obligatoire — détails dans `wm://docs/adapter-connection-reference` :

1. `adapter_type_list` → prends `adapterName` **tel quel**. JDBC = `JDBCAdapter`.
   `WmJDBCAdapter` est le **package** → 500 `[ART.114.232] Unable to get the
   adapter type`.
2. `adapter_connection_metadata` → le `systemName` de chaque propriété EST la clé
   de `connection_settings`. JDBC : `datasourceClass` (obligatoire), `serverName`,
   `portNumber`, `databaseName`, `user`, `password`, plus `transactionType` /
   `driverType` optionnels. Aucune URL JDBC n'est acceptée ici.
   La classe DataSource s'écrit `com.wm.dd.jdbcx.*` — avec un x : les
   `com.wm.dd.jdbc.*` que renvoie `jdbc_driver_list` sont des Driver, réservés
   aux pools.
3. `adapter_connection_create` avec `connection_alias` = chemin de dossiers
   partant de la racine minuscule du package (`petstoreapi.connections:petstore`)
   — **jamais** `PetstoreAPI.connections:petstore` : contrairement à `put_node`,
   `createConnectionNode` crée les dossiers manquants, donc ça ne lève aucune
   erreur mais fabrique un dossier nommé comme le package, et l'alias réel n'est
   plus celui que tu attends.
4. `adapter_connection_enable` : la création n'est **pas** validée (même `{}`
   passe en HTTP 200, le nœud naît désactivé). C'est l'activation qui teste
   vraiment la configuration.
5. `adapter_connection_state` → `connectionState: enabled`, `hasError: false`,
   puis `adapter_resource_domain_lookup` (`catalogNames`) pour prouver que la
   base répond.

## Services adaptateur JDBC : passe par les outils de haut niveau

- **CustomSQL** → `jdbc_custom_sql_create(service_name, package_name,
  connection_alias, sql, inputs=[{name, jdbc_type}], outputs=[…]?,
  result_row_field?)` ; **BatchInsert** → `jdbc_batch_insert_create(…, schema,
  table, exclude_columns=[clés serial])`. Ils construisent les ~30 propriétés
  du template, créent le nœud et **vérifient qu'il existe** (l'ART refuse des
  nœuds en silence, HTTP 200 quand même).
- Avec `adapter_service_create` brut : jamais de tableau JSON vide, entiers et
  booléens en chaînes, longueurs de tableaux cohérentes ; `customSQLcolInfo`
  renvoie `-1` dès qu'il y a jointure/sous-requête/fonction → fournis les
  colonnes toi-même. Détails : `wm://docs/adapter-service-reference`.
- FSL (`fsl_deploy`) : à réserver aux services sans listes de documents ni
  boucles ni `pub.date` — le compilateur IS 12.1 supprime les copies de
  recordList et le corps des WHILE sans erreur. Sinon `put_node`.

## Services Java sans Designer

`java_service_create` (corps de méthode, `imports`, `shared`, `inputs`/`outputs`
en forme courte, compilation javac) et `java_service_get`. Jamais de
`serviceAdd` + `putSource` à la main :
- IS garde **une classe Java par dossier** : `imports` et `shared` sont communs à
  tous les services Java du dossier (lis-les avec `java_service_get` avant de
  changer `shared`), et un service qui ne compile pas casse tout le dossier.
- `serviceAdd serviceType=java` n'écrit pas `svc_subtype` : ensuite chaque
  compilation du dossier plante (`NullPointerException ... "subStr" is null`) ;
  un service sans code donne `[ISS.0026.9106] No method X in class`. L'outil
  nomme le fautif ; `java_service_create` dessus le répare.
- Un `putSource` brut avec un `class` partiel EFFACE les imports / le code
  partagé du dossier, et verrouille tous les services Java du dossier.
- Erreur javac = HTTP 200 + `ok: false` côté IS : l'outil la remonte en erreur
  avec les diagnostics et remet l'ancien source (la classe en mémoire ne change pas).
- `put_node` crée aussi un service Java (`svc_type: "java"`, `svc_subtype`
  mis à `default`) mais n'écrit que la signature, pas le code.

## Triggers streaming (Kafka) sans Designer

Lis `wm://docs/msr-runtime-ops` puis : `streaming_connection_create` →
`streaming_event_source_create` (nom qualifié, `wm_default.eda.eventspec:` par
défaut ; le topic doit exister si l'auto-création est coupée) →
`streaming_trigger_create` (avec `handler_service` : IS génère
`<dossier>.<trigger>_:<label>_target`, l'outil le fait appeler ton handler,
active et attend) → `streaming_send_events` (via `wm.server.streaming:forward` :
`sendEvents` n'est pas opérationnel en 12.1 ; pas d'en-têtes Kafka en 12.1,
`header.timestamp` en ms epoch) → `streaming_trigger_list`
(`consumerTotalEvents`). À la main, la `target` va au niveau du trigger, pas
dans `process` (sinon perdue en silence). `updateTrigger` reconstruit tout depuis
ce qu'il reçoit : passe par `streaming_trigger_update` (`resource_monitor_service`
compris). Un `updateTrigger` brut avec le rapport tel quel (clés d'exécution,
copie de la spec dans `source`) répond 500 ET arrête le trigger. Beaucoup de services
`wm.server.streaming:*` répondent HTTP 200 + `success: "false"` : les outils en
font des erreurs.

## Suppression sûre

Avant `node_delete`, appelle `ns_dep_get_dependents` (il accepte un dossier :
seuls les utilisateurs HORS du dossier comptent) et ne supprime que si
`safe_to_delete` est vrai ; sinon les services de `external_dependents` cassent.
Pour un dossier, `node_delete` envoie le package propriétaire (`package`, déduit
sinon) : sans lui IS répond `[ISC.0081.9009] No package specified`. Après des
suppressions ou avant un export, `ns_dep_get_unresolved` (package, dossier ou
nœud ; `summary: true` pour un gros package) liste les références cassées, une
fois chacune, dans le nœud qui la porte (`in`, `reached_from`). IS y signale
aussi chaque `%nom%` d'un MAPSET à substitution globale, même défini : l'outil
les range dans `global_variables_defined` / `pipeline_variables` (pas des
problèmes). `package_delete` supprime un package même activé, sans aucun
contrôle de dépendances : `ns_dep_get_dependents` sur ses dossiers avant. IS
garde ensuite ses dossiers vidés en mémoire jusqu'au redémarrage
(`lingering_folders`) : inoffensifs ; `node_delete` ne les supprime qu'après
un `folder_create` qui les rattache à un package. Pour
renommer/déplacer un nœud en mettant à
jour ses références (INVOKE, rec_ref de signature, chemins typés des MAP) :
`ns_dep_refactor_preview` puis `ns_dep_refactor` (`changeNSName`, pas pour les
dossiers ; il crée les dossiers intermédiaires mais refuse un dossier racine
absent). Après une création/suppression, si le namespace semble incohérent,
`package_reload`.

## Garde-fous généraux

- Une seule source de vérité pour les chemins : les outils MCP. Pas de chemin de
  service inventé dans `service_invoke`.
- Lis le schéma de chaque outil (champs requis vs optionnels) avant l'appel.
- Multi-instances : `list_instances` puis passe `instance` si besoin.
- Vérifie systématiquement après mutation (`node_get`, `service_invoke`).

## SaaS : IBM webMethods Hybrid Integration (outils `saas_*`)

Les outils `saas_*` n'apparaissent que si un tenant est configuré. Lis d'abord
`wm://docs/saas-reference`, puis `saas_status`.

- **Clé API uniquement, jamais de session console.** Le serveur n'a le droit
  d'utiliser que les API accessibles avec la clé `X-INSTANCE-API-KEY` (créée dans
  la console IBM SaaS > instance > API Keys) : API publiques `/apis/v1|v2/rest`,
  control plane, routes « external » du tenant. Toute route de la console web
  (`/integration/rest/...` avec cookies, `/enterprise/v1/...`) est interdite. La
  clé vit dans un fichier (`WM_SAAS_API_KEY_FILE`, mode 600) : ne demande jamais
  de la coller dans la conversation.
- **Ce que la clé ne permet pas** (gap documenté pour la R&D dans
  `SAAS_API_GAP.md`) : créer ou modifier un flow service classique, activer son
  « Invoke over HTTP », le tester sur le Cloud Designtime (l'import n'accepte que
  des exports signés par IBM) ; supprimer un flow deploy-anywhere ; définir une
  REST API ou la rendre publique ; états et création des listeners, messaging ;
  mapping des runtimes, runtimes virtuels, restart d'un runtime ; outils MCP.
  Les routes publiques client applications / ingresses / credentials / services
  deploy-anywhere / `saas_project_sync` existent dans la couche API mais leur
  backend n'est pas déployé sur le tenant de test (404 IC_1118 / ORIGIN_4003) : les
  outils les portent déjà et renvoient ce message. Ne cherche pas de
  contournement, renvoie l'utilisateur à la console.
- **Deux types de flows.** `flow_service` (`fld_…_stage00.projects.<uid>.integrations:x`,
  invocable par `saas_flow_invoke` une fois le HTTP activé dans la console) et
  `deploy_anywhere` (`project.<projet>.integrations:x`, package IS du projet, créé
  par `saas_flow_create` / `saas_flow_migrate_from_is`, exécuté par
  `saas_flow_execute` (Cloud Designtime ou runtime), relu en FSL par
  `saas_flow_fsl_get`, supprimé par `saas_flow_delete` depuis 2026-11). Depuis du
  FSL : `saas_fsl_validate` puis `saas_flow_create_from_fsl`. Créer un flow
  service CLASSIQUE reste impossible avec la clé (vérifié le 2026-11-28). `saas_flow_list`
  montre les deux ; `saas_project_assets` seulement les flow services.
- **Migration IS → SaaS** : `saas_flow_migrate_from_is` (deploy-anywhere), puis
  `saas_flow_compare_with_is` sur plusieurs jeux d'entrées (exécution par la clé API
  côté SaaS) et `saas_flow_fsl_get` pour relire. Une migration n'est finie que si
  tous les cas sont identiques. Piège identifié (2026-10-08) : le
  tenant écrit les étiquettes des branches sans échapper les guillemets dans le
  flow.xml généré (`NAME="%x% == "a""`), donc `%x% == "a"` ne matche jamais
  (Cloud Designtime ET runtimes synchronisés). Les outils écrivent désormais
  `%x% == 'a'` (ou une regex), `3 > %n%` au lieu de `%n% < 3` (le `<` coupe aussi
  l'étiquette), et convertissent toute BRANCH « switch » en
  IF / ELSE IF / ELSE, seul modèle que l'éditeur cloud affiche.
- **Jamais** `POST /apis/v1/rest/projects/{p}/flows/{f}/run` pour un flow avec
  entrées : cette route ignore le corps. `saas_flow_invoke` passe par l'URL HTTP.
- **Tenant partagé** (souvent des centaines de projets de collègues) : n'écris que
  dans tes propres projets et dans un projet de test dédié, lecture seule ailleurs.
- **Écarts doc / tenant vérifiés (2026-10-16)** : lecture d'une variable projet en
  GET (la doc dit POST), route `variables/sync` en 404, export des logs de flow
  services en paramètres de requête (pas de corps JSON sur un GET), une règle
  d'alerte créée par l'API naît inactive et exige un destinataire, exécution deploy-anywhere servie sous
  `/integration/rest/api/edge/flow/execute/<uid>/<flow>` (la doc dit `/wmia/...`),
  delete (405) et fsl convert (échec) absents de cette version du tenant.
