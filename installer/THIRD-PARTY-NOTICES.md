# Drittanbieter-Komponenten im Windows-Installer

## stable-diffusion.cpp

Der Installer bündelt die Windows-x64-CPU- und Vulkan-Builds von stable-diffusion.cpp. Die Engine steht unter MIT-Lizenz; die vollständige Upstream-Lizenz wird im Installer unter Docs/Third-Party/stable-diffusion.cpp-LICENSE.txt mitgeliefert.

Upstream-Projekt: https://github.com/leejet/stable-diffusion.cpp
Gepinnter Release: master-1163-0915ceb

## Microsoft Visual C++ Redistributable

Der Installer enthält das offizielle x64 Microsoft Visual C++ v14 Redistributable. Der Setup-Assistent fordert Administratorrechte an und führt es mit /install /quiet /norestart aus. Microsoft-Downloadquelle: https://aka.ms/vc14/vc_redist.x64.exe

Microsoft dokumentiert die aktuellen x64-Redistributables und deren Weitergabebedingungen hier:
https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist?view=msvc-170

Das Buildskript prüft vor der Aufnahme in den Installer die gültige Authenticode-Signatur des Microsoft-Pakets.

## KI-Modellgewichte

Modellgewichte, LoRAs und weitere Modellkomponenten sind nicht Bestandteil des Installers. Sie werden vom Anwender im Programm ausgewählt und direkt aus der jeweiligen Originalquelle bezogen. Für jede Modellkomponente gelten deren eigene Lizenzbedingungen.
