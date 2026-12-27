/* Ce que proposent Accueil, Nouveautés et Radio sur téléphone : les sélections, les classements, les genres et les stations.
   Le pendant de `DiscoverCatalog.swift` : les deux se tiennent à jour ensemble.
   Couleurs d'un dessin : fond (haut, bas), puis les deux teintes du motif. */
"use strict";

const Catalogue = (() => {
  const sel = (id, title) => ({ id, title });
  const topFrance = sel("1109890291", "Top France");
  const friday = sel("1478649355", "Les nouveautés du vendredi");
  const actuRap = sel("1071669561", "Actu Rap");
  const best2026 = sel("15856105481", "Le meilleur du rap français 2026");
  /** La carte de l'année quand ton propre bilan n'est pas prêt. */
  const bestOfYear = { year: "2026", ...best2026 };

  const station = (id, title, tagline, motif, hexes, source, overline = "Station de radio") => ({ id, title, tagline, motif, hexes, source, overline });
  const radio = (id) => ({ radio: id }), selection = (id) => ({ selection: id });
  const mine = station("mine", "Ta station", "Tes artistes, et ceux qui leur ressemblent.", "pulse", ["#F0503C", "#B01E4E", "#FFB36B", "#FF7A8A"], { mine: true });
  const discovery = station("discovery", "Découverte", "Des artistes que tu n'as jamais écoutés.", "beams", ["#1B1464", "#0B3B5C", "#7B5CFF", "#2FD6B5"], { discovery: true }, "Tes mix sur mesure");
  const moods = [
    station("chill", "Détente", "Des sons apaisants pour souffler un peu.", "breath", ["#57AEF5", "#3E8FE0", "#DDF6FF", "#FFFFFF"], selection("1290316405")),
    station("melancholy", "Mélancolie", "Pour les soirs où ça ne va pas trop.", "heart", ["#E2483A", "#B92B3C", "#FFE1D6", "#FFFFFF"], radio("39051")),
    station("goodmood", "Bonne humeur", "De quoi bien démarrer la journée.", "sun", ["#F4B033", "#EE8A2B", "#FFF6DA", "#FFFFFF"], selection("944669465")),
    station("energy", "Énergie", "Du gros son pour te réveiller.", "bars", ["#D6246E", "#6A1B9A", "#FFE24D", "#FF7A3D"], radio("44784")),
    station("focus", "Concentration", "Pour travailler sans être dérangé.", "waves", ["#1F7A6B", "#0F4C5C", "#C9FFE9", "#FFFFFF"], radio("38225")),
    station("roadtrip", "Roadtrip", "Fenêtres ouvertes, volume à fond.", "road", ["#FF8A4C", "#5B2A86", "#FFFFFF", "#FFE08A"], radio("45104")),
    station("fire", "Au coin du feu", "Au chaud, tout doucement.", "embers", ["#2B0F0A", "#120505", "#FFB45E", "#FF5A2A"], radio("39031")),
    station("acoustic", "Pause acoustique", "Une guitare, une voix, rien d'autre.", "waves", ["#C98A5B", "#7A4A35", "#FFF1DE", "#FFFFFF"], radio("38435")),
    station("sport", "Sport", "Du rap pour ne rien lâcher.", "bars", ["#101820", "#05080C", "#8CFF5A", "#17C3B2"], selection("1605267425")),
    station("party", "Faire la fête", "Tout le monde sur la piste.", "beams", ["#3A0CA3", "#B5179E", "#FFD166", "#FF5D8F"], selection("1061059991")),
  ];
  /** L'ambiance proposée en haut de l'accueil, selon l'heure. */
  const moodAt = (hour) => {
    const id = hour >= 5 && hour < 10 ? "goodmood" : hour >= 10 && hour < 14 ? "energy" : hour >= 14 && hour < 18 ? "focus" : hour >= 18 && hour < 23 ? "chill" : "fire";
    return moods.find((m) => m.id === id);
  };

  const chart = (s, badge, name, footer, hexes) => ({ ...s, badge, name, footer, hexes });
  const charts = [
    chart(topFrance, "Top 100", "France", "En ce moment", ["#E5322D", "#1B1F8A", "#FFFFFF", "#7FA8FF"]),
    chart(sel("3155776842", "Top monde"), "Top 100", "Monde", "En ce moment", ["#EF4136", "#F9826C", "#FFFFFF", "#FFD9D0"]),
    chart(best2026, "Le meilleur", "Rap français", "2026", ["#0B2BD8", "#0A1466", "#6FB4FF", "#FFFFFF"]),
    chart(sel("15856108561", "Le meilleur du R&B français 2026"), "Le meilleur", "R&B français", "2026", ["#C2185B", "#5E1675", "#FFB3D1", "#FFFFFF"]),
    chart(sel("15856110301", "Le meilleur du shatta 2026"), "Le meilleur", "Shatta", "2026", ["#0E8F6E", "#064B4F", "#C8FF6B", "#FFFFFF"]),
    chart(sel("15856107601", "Le meilleur de l'afro France 2026"), "Le meilleur", "Afro France", "2026", ["#F08A24", "#9C2F14", "#FFE9A8", "#FFFFFF"]),
  ];

  /** Les grandes cartes de « Nouveautés ». */
  const features = [
    { ...friday, overline: "Playlist mise à jour", subtitle: "Toutes les sorties, chaque vendredi" },
    { ...actuRap, overline: "Playlist mise à jour", subtitle: "Le rap français du moment" },
    { ...sel("3272614282", "Rapstars"), overline: "En ce moment", subtitle: "Les têtes d'affiche du rap" },
    { ...sel("1189520191", "Bleu Blanc Hits"), overline: "En ce moment", subtitle: "Les hits français" },
  ];

  /** `radioId` : radio du serveur ; sans elle, la première sélection sert de station. */
  const genre = (id, title, motif, hexes, radioId, list) => {
    const selections = list.map(([key, name]) => sel(key, name));
    return { id, title, motif, hexes, selections, station: station(`genre-${id}`, title, "", motif, hexes, radioId ? radio(radioId) : selection(selections[0].id)) };
  };
  const genres = [
    genre("rapfr", "Rap français", "stripes", ["#2F6BFF", "#101B6B", "#9CC8FF", "#FFFFFF"], "39021", [["1071669561", "Actu Rap"], ["3272614282", "Rapstars"], ["15856105481", "Le meilleur de 2026"],
      ["9087294502", "Chill Rap FR"], ["5175061384", "Rapstars : années 2010"], ["1605267425", "Rap Training"]]),
    genre("rapus", "Rap US", "stripes", ["#D7263D", "#4A0D1C", "#FF9AA2", "#FFFFFF"], "31021", [["1996494362", "Rap Bangers"], ["6682665064", "Fresh Rap"], ["1719648481", "Rap Workout"],
      ["4676818664", "Rap des années 2000"], ["1724212365", "Rap des années 90"]]),
    genre("afro", "Afro et shatta", "sun", ["#F28C28", "#9A2A10", "#FFE08A", "#FFFFFF"], "", [["1440933255", "Hits Afro France"], ["1072714781", "Soirée Shatta"], ["9032932862", "Soirée Afro"],
      ["15856110301", "Shatta 2026"], ["1257036831", "New Afro"], ["7437750224", "Afro Chill"]]),
    genre("rnb", "R&B", "waves", ["#8E44AD", "#3B1053", "#E8B7FF", "#FFFFFF"], "30881", [["1384018035", "Hits R&B France"], ["1999466402", "R&B Hits"], ["15856108561", "R&B français 2026"],
      ["2021225582", "Fresh R&B"], ["3196481502", "Chill R&B"]]),
    genre("pop", "Pop", "pulse", ["#FF5DA2", "#B3207A", "#FFD6EA", "#FFFFFF"], "31061", [["3155776842", "Top monde"], ["1036183001", "Pop Essentials"], ["2532117644", "Pop Workout"], ["2097558104", "Party Hits"]]),
    genre("electro", "Électro", "bars", ["#00A7C7", "#0B2A5B", "#9BF6FF", "#FFFFFF"], "30621", [["1902101402", "Electronic Hits"], ["2249258602", "New Dance"], ["12673058961", "Afro House"],
      ["9590427822", "Deep House"], ["1371651955", "Chill House"]]),
    genre("chanson", "Chanson et variété", "waves", ["#3D5A80", "#1B263B", "#E0FBFC", "#FFFFFF"], "42522", [["957995855", "Actu Chanson"], ["1189520191", "Bleu Blanc Hits"],
      ["1420459465", "Essentiels variété française"], ["700895155", "Essentiels chanson française"]]),
    genre("rock", "Rock", "stripes", ["#8D5524", "#2C1608", "#FFD8A8", "#FFFFFF"], "42182", [["15980949923", "Le meilleur du rock 2026"], ["2558770224", "Rock the Party"], ["1402845615", "New Alternative"]]),
    genre("latino", "Latino", "beams", ["#E63946", "#9D0208", "#FFD166", "#FFFFFF"], "36791", [["178699142", "Fuego Latino"], ["1273315391", "Reggaeton Hits"]]),
    genre("jazz", "Jazz", "waves", ["#B08D3C", "#3A2A0C", "#FFEFC2", "#FFFFFF"], "31031", [["1914526462", "Chill Jazz"], ["1311336155", "Jazz Lounge"]]),
    genre("sport", "Sport", "bars", ["#2B3A42", "#0B1215", "#8CFF5A", "#17C3B2"], "", [["1605267425", "Rap Training"], ["12593959543", "Power Sport Hits"], ["1459249921", "La playlist pour courir"], ["1719648481", "Rap Workout"]]),
    genre("fete", "Fête", "beams", ["#7209B7", "#3A0CA3", "#FFD166", "#FF5D8F"], "", [["1061059991", "Soirée au top"], ["1072714781", "Soirée Shatta"], ["2097558104", "Party Hits"], ["1291471565", "Dance Party"]]),
  ];

  /** Les neuf couleurs d'un dégradé qui ondule, ligne par ligne. */
  const meshes = {
    discoveries: ["#F5452F", "#E8395B", "#F4A08C", "#C9283A", "#FF6B57", "#F7B3A5", "#F08C8C", "#EE5F70", "#F6A6A6"],
    repeat: ["#5B2BD9", "#7E3FF2", "#F05FB0", "#2D1B88", "#A44BF0", "#FF8A6B", "#1D1460", "#5A35C8", "#E0559B"],
    daily: ["#123C7A", "#1E7F8C", "#4CB944", "#0F2A66", "#2AA9B8", "#62D26F", "#14406F", "#49BFD0", "#3A9DB5"],
    year: ["#F2C14E", "#F78154", "#E84855", "#F6AE2D", "#F25C54", "#B5179E", "#F26419", "#9D4EDD", "#5A189A"],
  };

  // Le nom complet d'abord (« Le meilleur du rap français 2026 ») : un genre abrège les siens.
  const titles = new Map();
  for (const s of [topFrance, friday, ...charts, ...features, ...genres.flatMap((g) => g.selections)]) if (!titles.has(s.id)) titles.set(s.id, s.title);

  return {
    topFrance, friday, actuRap, bestOfYear, mine, discovery, moods, moodAt, charts, features, genres,
    mesh: (id) => meshes[id] || meshes.daily,
    title: (id) => titles.get(String(id)) || "",
    chart: (id) => charts.find((c) => c.id === String(id)),
    genre: (id) => genres.find((g) => g.id === id),
    /** La pochette d'un de ses titres ; le rang dépend du numéro, deux sélections qui commencent pareil n'ont pas la même. */
    cover(album) {
      const covers = (album.tracks || []).slice(0, 8).map((t) => t.cover_url).filter(Boolean);
      return covers.length ? covers[Math.floor(Number(album.source_id || 0) / 10) % covers.length] : album.cover_url;
    },
  };
})();
