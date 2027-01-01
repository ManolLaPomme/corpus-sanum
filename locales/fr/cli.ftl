## Command line program.
cli-bad-json = Le JSON donné n'est pas un objet valide.
cli-bad-field = « { $text } » : écris nom=valeur.
cli-error = Erreur : { $detail }
cli-refused = Refusé : { $detail }
cli-warning = Attention : { $detail } (clé : { $key })
cli-confirm-hint = Rien n'a changé. Relance avec --yes pour accepter, ou --confirm <clé>.
cli-notice = À savoir : { $detail }
cli-warning-plain = Attention : { $detail }
cli-done = Fait : { $action }.
cli-created = Données créées dans { $path }.
cli-action-line = { $id } — { $label } : { $help }
cli-setting-line = { $id } — { $label } : { $value } { $unit } ({ $layer })
cli-layer-shipped = valeur livrée
cli-layer-tuned = valeur réglée
cli-layer-person = ta valeur
cli-value-yes = oui
cli-value-no = non
cli-settings-version = Version des réglages : { $value }
cli-conflicts = { $count ->
       [0] Aucun choix en attente.
       [one] Un choix en attente.
       *[other] { $count } choix en attente.
    }
cli-sync-written = Changements écrits dans { $path }.
cli-bad-sync-file = Ce fichier n'est pas un fichier d'échange.
cli-sync-ok = Changements reçus.
cli-sync-resend = Ce fichier est ancien : demande-en un nouveau à l'autre appareil.
cli-sync-sender-obsolete = Ce fichier date d'avant « Tout supprimer » : rien n'a été repris. L'autre appareil s'effacera quand il recevra un fichier d'ici.
cli-sync-wiped = Tout a aussi été supprimé ici, comme sur l'autre appareil.
cli-sync-sender-must-rejoin = L'autre appareil a été retiré : il doit repartir d'une copie (invite).
cli-sync-removed = Cet appareil a été retiré de tes appareils : rien n'a été repris. Fais-le repartir d'une copie (invite, depuis un autre appareil).
cli-audit-found = Trouvé dans { $path }
cli-audit-count = { $count ->
       [0] Texte introuvable dans les fichiers.
       [one] Texte trouvé dans un fichier.
       *[other] Texte trouvé dans { $count } fichiers.
    }
cli-help-about = Corpus sans écran : tout ce que l'application sait faire.
cli-help-init = Créer une personne dans le dossier.
cli-help-actions = Lister les actions.
cli-help-describe = Décrire les actions (JSON) : champs, limites, libellés.
cli-help-do = Lancer une action : corpus do goal.add title=Trail deadline=2027-06-12
cli-help-show = Voir les données (tout, une sorte, ou un enregistrement).
cli-help-settings = Voir les réglages et d'où vient chaque valeur.
cli-help-conflicts = Voir les choix en attente.
cli-help-export = Tout exporter dans un fichier JSON lisible.
cli-help-import = Importer un export (sur des données vides).
cli-help-backup = Déposer la copie du jour dans un dossier.
cli-help-wipe = Tout supprimer.
cli-help-erase = Effacer quelque chose pour de bon.
cli-help-invite = Jumeler un nouvel appareil : créer son dossier à partir de celui-ci.
cli-help-sync-out = Écrire dans un fichier ce qui manque à un autre appareil.
cli-help-sync-in = Lire un fichier écrit par un autre appareil.
cli-help-forget-backup = Ne plus utiliser un dossier de sauvegarde (ce qu'il contient y reste).
cli-help-audit = Chercher un texte dans tous les fichiers du dossier, bruts et décodés.
cli-help-languages = Langues disponibles.
cli-help-arg-store = Dossier des données d'une personne sur cet appareil.
cli-help-arg-today = Date du jour (AAAA-MM-JJ) ; sinon la date du système (UTC).
cli-help-arg-time = Heure (HH:MM).
cli-help-arg-lang = Langue des messages (nom d'un dossier de langue, ou qps-ploc).
cli-help-arg-locales = Dossier des dossiers de langue.
cli-help-arg-author = Qui agit : person, ai_approved, connector, migration, app.
