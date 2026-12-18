#set page(paper: "a5")
#set heading(numbering: "1.")

= Introduzione <intro>

Questo è un *documento di prova* per l'IDE, con una formula
$ sum_(k=1)^n k = (n(n+1)) / 2 $
e un rimando a @intro. Visita #link("https://typst.app")[typst.app].

#include "capitoli/metodo.typ"

#figure(image("img/logo.svg", width: 40%), caption: [Un logo]) <logo>

#let saluto(nome, punteggiatura: "!") = [Ciao, #nome#punteggiatura]
#saluto[mondo]
